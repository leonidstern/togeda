// Step sequencer for drum tracks (Leo 2026-11-28, pick 4): a drum track's MIDI clip as a grid, a row per drum and
// a column per step, like Logic's Step Sequencer and a drum machine. Click a step to add or take out a hit, drag
// along a row (or across rows) to paint, Cmd-drag a hit up or down for its velocity. The steps cover the clip's
// loop, or the whole clip without one, a page of 4 bars at a time. Notes are the clip's own (the piano roll shows
// the same ones): a hit is a note that starts inside the step, one step long.
import { useEffect, useRef, useState } from "react";
import { cx, Seg, segItemSm, segOn } from "../../ui/kit";
import { C } from "../../palette";
import { dragEnded, dragStarted } from "../drags";
import { isMac } from "../keys";
import { info } from "../info";
import { drumName } from "../midiTools";
import { PPQ, withTake, type Clip, type Note } from "../model";
import { useApp } from "./ctx";
import { hearNote, noteName } from "./PianoRoll";

/** The kit every drum clip shows, top to bottom (GM numbers), before any other pitch it uses. */
const KIT = [36, 38, 39, 37, 42, 46, 44, 45, 47, 50, 49, 51, 56, 54];
const STEPS_MAX = 64;
const SIZES = [{ id: PPQ / 2, label: "1/8" }, { id: PPQ / 4, label: "1/16" }, { id: PPQ / 8, label: "1/32" }];
let stepSize = PPQ / 4; // per person, for the page's life

type Paint = { on: boolean; v: number; cells: Map<string, { p: number; i: number }>; vel?: { key: string; y0: number; v0: number; ids: string[] } };

export function StepSeq({ clip, color }: { clip: Clip; color: string }) {
  const app = useApp();
  const { model, canEdit, undo } = app;
  const [size, setSize] = useState(stepSize);
  const [page, setPage] = useState({ clip: clip.id, n: 0 });
  const [draft, setDraft] = useState<Paint | null>(null);
  const [, tick] = useState(0);
  const paint = useRef<Paint | null>(null);
  const edit = canEdit() && app.st.tryTake?.clip !== clip.id;

  const fpt = model.midiFramesPerTick();
  const o = clip.span.o / fpt, len = clip.span.n / fpt;
  const [a, b] = clip.ml ? [clip.ml[0], clip.ml[0] + clip.ml[1]] : [o, o + len];
  const all = Math.max(1, Math.ceil((b - a) / size));
  const pages = Math.ceil(all / STEPS_MAX), pg = page.clip === clip.id ? Math.min(page.n, pages - 1) : 0;
  const first = pg * STEPS_MAX, count = Math.min(STEPS_MAX, all - first);
  const start = (i: number) => a + (first + i) * size;
  const notes: Note[] = withTake(clip, app.st.tryTake).notes ?? [];

  const used = [...new Set(notes.map((n) => n.p))];
  const rows = [...KIT, ...used.filter((p) => !KIT.includes(p)).sort((x, y) => x - y)];
  /** The notes that start inside step i of row p. */
  const hits = (p: number, i: number) => notes.filter((n) => n.p === p && n.t >= start(i) && n.t < start(i) + size);

  // The playhead's step (on the clip's loop), redrawn as it moves.
  const stepAt = (ph: number) => {
    const src = ph - clip.span.s + o;
    return src >= a && ph < model.clipEnd(clip) && ph >= clip.span.s ? Math.floor(((((src - a) % (b - a)) + (b - a)) % (b - a)) / size) - first : -1;
  };
  const playStep = stepAt(app.playhead());
  const stepNow = useRef(stepAt);
  stepNow.current = stepAt;
  useEffect(() => {
    // Only when the step changes: the grid is up to a thousand cells.
    let raf = 0, last = stepNow.current(app.playhead());
    const loop = () => { const k = stepNow.current(app.playhead()); if (k !== last) { last = k; tick((x) => x + 1); } raf = requestAnimationFrame(loop); };
    raf = requestAnimationFrame(loop);
    return () => cancelAnimationFrame(raf);
  }, []);

  const isOn = (p: number, i: number) => {
    const d = draft?.cells.get(`${p}:${i}`);
    return d ? draft!.on : hits(p, i).some((n) => !n.off);
  };
  const velOf = (p: number, i: number) => {
    if (draft?.vel?.key === `${p}:${i}`) return draft.v;
    if (draft?.cells.has(`${p}:${i}`)) return draft.v;
    return Math.max(0, ...hits(p, i).map((n) => n.v));
  };

  const cellAt = (ev: { clientX: number; clientY: number }) => {
    const el = document.elementFromPoint(ev.clientX, ev.clientY) as HTMLElement | null;
    const k = el?.closest<HTMLElement>("[data-step]")?.dataset.step;
    if (!k) return null;
    const [p, i] = k.split(":").map(Number);
    return { p, i };
  };
  const down = (ev: React.PointerEvent, p: number, i: number) => {
    if (ev.button !== 0 || !edit) return;
    ev.preventDefault();
    (ev.currentTarget as HTMLElement).setPointerCapture(ev.pointerId);
    const on = hits(p, i).some((n) => !n.off);
    if (on && (isMac ? ev.metaKey : ev.ctrlKey)) {
      // Cmd-drag a hit: its velocity.
      const hs = hits(p, i);
      paint.current = { on: true, v: hs[0].v, cells: new Map(), vel: { key: `${p}:${i}`, y0: ev.clientY, v0: hs[0].v, ids: hs.map((n) => n.id) } };
    } else {
      paint.current = { on: !on, v: 100, cells: new Map([[`${p}:${i}`, { p, i }]]) };
      if (!on) hearNote(p, 100);
    }
    setDraft({ ...paint.current });
    dragStarted(() => { paint.current = null; setDraft(null); });
  };
  const move = (ev: React.PointerEvent) => {
    const pt = paint.current;
    if (!pt) {
      const c = cellAt(ev);
      if (c) info.dom(`${drumName(c.p) ?? noteName(c.p)} · step ${first + c.i + 1} · ${model.barsText(start(c.i) - o + clip.span.s)} · click to ${isOn(c.p, c.i) ? "take out the hit" : "add a hit"}, drag to paint, Cmd-drag a hit for its velocity`);
      return;
    }
    if (pt.vel) {
      pt.v = Math.max(1, Math.min(127, Math.round(pt.vel.v0 + (pt.vel.y0 - ev.clientY) / 1.5)));
      info.drag(`Velocity ${pt.v}`);
      setDraft({ ...pt });
      return;
    }
    const c = cellAt(ev);
    if (!c || pt.cells.has(`${c.p}:${c.i}`)) return;
    pt.cells.set(`${c.p}:${c.i}`, c);
    if (pt.on) hearNote(c.p, pt.v);
    setDraft({ ...pt, cells: new Map(pt.cells) });
  };
  const up = () => {
    const pt = paint.current;
    paint.current = null;
    setDraft(null);
    if (!pt) return;
    dragEnded(); info.drag("");
    if (pt.vel) {
      const ids = new Set(pt.vel.ids);
      undo.step("Change Velocity", () => { model.editNotes(clip.id, { put: notes.filter((n) => ids.has(n.id)).map((n) => ({ ...n, v: pt.v })) }); });
      return;
    }
    const remove: string[] = [], put: Note[] = [];
    for (const { p, i } of pt.cells.values()) {
      const hs = hits(p, i);
      if (pt.on) {
        if (hs.some((n) => !n.off)) continue;
        // A hit switched off (0 in the roll) comes back on; otherwise a new one, a step long.
        if (hs.length) put.push(...hs.map((n) => ({ ...n, off: false })));
        else put.push({ p, t: start(i), d: size, v: pt.v } as Note);
      } else remove.push(...hs.map((n) => n.id));
    }
    if (!put.length && !remove.length) return;
    const n = pt.cells.size;
    undo.step(pt.on ? (n > 1 ? "Add Steps" : "Add Step") : n > 1 ? "Clear Steps" : "Clear Step", () => { model.editNotes(clip.id, { put, remove }); });
  };

  const cols = `repeat(${count}, minmax(8px, 1fr))`;
  return (
    <div id="step-seq" data-steps={count} data-page={pg} data-size={size} className="flex-1 min-w-0 flex flex-col bg-lane overflow-hidden"
      onPointerLeave={() => { if (!paint.current) info.dom(""); }}>
      <div className="h-[24px] flex-none flex items-center gap-2 px-1.5 border-b border-line">
        <Seg role="radiogroup" aria-label="Step size" className="w-fit">
          {SIZES.map((s) => (
            <button key={s.id} type="button" role="radio" aria-checked={size === s.id} data-step-size={s.label}
              className={cx(segItemSm, size === s.id && segOn)} onClick={() => { stepSize = s.id; setSize(s.id); }}>{s.label}</button>
          ))}
        </Seg>
        <span className="text-text2 text-sm whitespace-nowrap">{all} steps{clip.ml ? " · the clip's loop" : ""}</span>
        {pages > 1 && (
          <span className="flex items-center gap-1 ml-auto">
            <button type="button" data-step-page="prev" disabled={pg === 0} className={cx(segItemSm, "bg-ctl text-text")} onClick={() => setPage({ clip: clip.id, n: pg - 1 })}>‹</button>
            <span className="text-text2 text-sm whitespace-nowrap">Steps {first + 1}–{first + count}</span>
            <button type="button" data-step-page="next" disabled={pg >= pages - 1} className={cx(segItemSm, "bg-ctl text-text")} onClick={() => setPage({ clip: clip.id, n: pg + 1 })}>›</button>
          </span>
        )}
      </div>
      <div className="flex-1 min-h-0 overflow-y-auto">
        {rows.map((p) => (
          <div key={p} className="flex items-stretch h-[18px] mb-px">
            <button type="button" data-step-row={p} className="w-[76px] flex-none text-left px-1.5 border-0 bg-panel text-text2 text-xs whitespace-nowrap overflow-hidden"
              onClick={() => hearNote(p, 100)}>{drumName(p) ?? noteName(p)}</button>
            <div className="flex-1 grid gap-px pl-px" style={{ gridTemplateColumns: cols }}>
              {Array.from({ length: count }, (_, i) => {
                const on = isOn(p, i), v = velOf(p, i), at = (first + i) * size;
                const shade = at % model.ticksPerBar() === 0 ? "bg-white/[0.15]" : at % PPQ === 0 ? "bg-white/[0.09]" : "bg-white/[0.05]";
                return (
                  <div key={i} data-step={`${p}:${i}`} data-on={on ? 1 : 0} role="presentation"
                    className={cx("rounded-1 touch-none", !on && shade)}
                    style={{ background: on ? color : undefined, opacity: on ? 0.35 + 0.65 * (v / 127) : undefined,
                      boxShadow: i === playStep ? `inset 0 0 0 1px ${C.white}` : undefined }}
                    onPointerDown={(ev) => down(ev, p, i)} onPointerMove={move} onPointerUp={up} onPointerCancel={up} />
                );
              })}
            </div>
          </div>
        ))}
      </div>
    </div>
  );
}
