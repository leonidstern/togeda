// The piano roll's third column (Leo 2026-11-28, "do recs and quantize" on the
// Live ideas): the project's Scale (26), Fold (31), Draw mode (32) and the note
// tools (28 + Quantize) on the selected notes, or on all of the clip's notes
// when none are selected. Each tool is one Undo step. Agents run the same
// tools (midiOps.ts transformNotes, `togeda transform`).

import { useState } from "react";
import { ToggleButton } from "react-aria-components";
import { cx, Push, Seg, segItemSm, segOn, Select } from "../../ui/kit";
import { useSignal } from "../../ui/store";
import { PPQ, type Clip, type Note, type NoteOps } from "../model";
import { PLAYS, playsOf, ROOTS, SCALES, TOOLS, UTILITIES, toolDefaults, transform, type Tool, type ToolSettings } from "../midiTools";
import { useApp } from "./ctx";
import { ScrubField } from "./ScrubField";
import { noteName } from "./PianoRoll";
import { fmtBars, parseBars } from "../values";

const GRIDS = [
  { id: String(PPQ), label: "1/4" }, { id: String(PPQ / 2), label: "1/8" }, { id: String(PPQ / 4), label: "1/16" }, { id: String(PPQ / 8), label: "1/32" },
  { id: String(Math.round(PPQ / 3)), label: "1/8T" }, { id: String(Math.round(PPQ / 6)), label: "1/16T" },
];
const SHORT = [{ id: String(PPQ / 16), label: "1/64" }, { id: String(PPQ / 8), label: "1/32" }, { id: String(PPQ / 4), label: "1/16" }];
/** Occurrence and recurrence as one pick (pick 64): which passes of the clip's loop a note plays on. */
const grid = "grid grid-cols-[56px_minmax(0,1fr)] gap-x-1.5 gap-y-1.5 items-center";
const rowLabel = "text-text2 whitespace-nowrap";
const pct = "w-[52px] h-ctl-sm bg-lane border-0 rounded-2 px-2 text-sm shadow-[inset_0_0_0_1px_var(--color-seg)] disabled:opacity-40";

/** A whole number field, typed (Enter or leaving it sets it). */
function Num({ id, label, value, min, max, onSet }: { id: string; label: string; value: number; min: number; max: number; onSet: (v: number) => void }) {
  const [text, setText] = useState<string | null>(null);
  const done = () => { if (text !== null) { const v = Number(text); if (Number.isFinite(v)) onSet(Math.max(min, Math.min(max, Math.round(v)))); setText(null); } };
  return <input id={id} aria-label={label} className={pct} inputMode="decimal" value={text ?? String(value)}
    onChange={(e) => setText(e.target.value)} onBlur={done} onKeyDown={(e) => { if (e.key === "Enter") { done(); (e.target as HTMLInputElement).blur(); } }} />;
}

export function NoteTools({ c, part }: { c: Clip; part: "notes" | "tools" }) {
  const app = useApp();
  const { model, canEdit, undo, st, ui, toast } = app;
  useSignal(ui);
  const edit = canEdit();
  const scale = model.scale();
  const [tool, setTool] = useState<Tool>("quantize");
  const [sets, setSets] = useState<Record<string, ToolSettings>>({});
  const set = { ...toolDefaults(tool), ...sets[tool] };
  const put = (k: keyof ToolSettings, v: unknown) => setSets({ ...sets, [tool]: { ...set, [k]: v } });
  const picked = st.noteSel.clip === c.id ? (c.notes ?? []).filter((n) => st.noteSel.ids.includes(n.id)) : [];
  const target = picked.length ? picked : c.notes ?? [];
  const bump = () => { ui.bump(); app.act.invalidate(); };
  const [len, setLen] = useState(PPQ / 4);
  const apply = (tool0: Tool = tool, set0: ToolSettings = set, label0?: string) => {
    if (!edit || !target.length) return;
    const origin = model.midiSourceTick(c, model.tempoMap().tickOfBar(Math.floor(model.tempoMap().barAt(c.span.s) + 1e-9)));
    const ch = transform(tool0, target, { ...toolDefaults(tool0), ...set0 }, scale, origin);
    const label = label0 ?? TOOLS.find((x) => x.id === tool0)!.label;
    let ids: string[] = [];
    undo.step(label, () => { ids = model.editNotes(c.id, { put: ch.put, remove: ch.remove }) ?? []; });
    // Notes a tool made (Arpeggiate, Ornament) stay selected with the rest.
    if (picked.length) st.noteSel = { clip: c.id, ids: [...new Set([...picked.map((n) => n.id).filter((id) => !ch.remove.includes(id)), ...ids])] };
    toast(`${label}: ${target.length} note${target.length === 1 ? "" : "s"}${picked.length ? "" : " (the whole clip)"}.`);
    bump();
  };
  const fold = st.rollFold;
  /** One value for every selected note, or "mixed". */
  const common = <T,>(f: (n: Note) => T) => { const vs = [...new Set(picked.map((n) => String(f(n))))]; return vs.length === 1 ? vs[0] : "mixed"; };
  const setOps = (name: string, f: (o: NoteOps) => NoteOps) => {
    if (!edit || !picked.length) return;
    undo.step(name, () => { model.editNotes(c.id, { put: picked.map((n) => { const op = f({ ...(n.op ?? {}) }); for (const k of Object.keys(op) as (keyof NoteOps)[]) if (op[k] === undefined) delete op[k]; return { ...n, op: Object.keys(op).length ? op : undefined }; }) }); });
    bump();
  };
  return (
    <div className="flex-1 min-h-0 px-2.5 py-2 flex flex-col gap-1.5 overflow-y-auto [&>*]:shrink-0">
      {part === "notes" && <>
      {picked.length > 0 && <Selected c={c} picked={picked} />}
      <div className={grid}>
        {/* 26: the project's scale, for every MIDI clip; agents are told it too. */}
        <span className={rowLabel}>Scale</span>
        <span className="flex items-center gap-1">
          <Select id="scale-root" label="Scale root" small isDisabled={!edit} className="w-fit" value={scale ? String(scale.root) : "none"}
            options={[{ id: "none", label: "None" }, ...ROOTS.map((r, i) => ({ id: String(i), label: r }))]}
            onChange={(v) => undo.step("Scale", () => model.setScale(v === "none" ? null : { root: Number(v), mode: scale?.mode ?? "major" }))} />
          {scale && <Select id="scale-mode" label="Scale" small isDisabled={!edit} className="w-fit" value={scale.mode}
            options={Object.entries(SCALES).map(([id, x]) => ({ id, label: x.label }))}
            onChange={(v) => undo.step("Scale", () => model.setScale({ root: scale.root, mode: v }))} />}
        </span>
        {/* 31: Fold to the rows with notes, or the scale's. */}
        <span className={rowLabel}>Fold</span>
        <Seg role="radiogroup" aria-label="Fold the piano roll" className="w-fit">
          {(["off", "notes", "scale"] as const).map((f) => (
            <button key={f} type="button" role="radio" aria-checked={fold === f} data-fold={f} disabled={f === "scale" && !scale}
              className={cx(segItemSm, fold === f && segOn)} onClick={() => { st.rollFold = f; bump(); }}>{f === "off" ? "Off" : f === "notes" ? "Notes" : "Scale"}</button>
          ))}
        </Seg>
      </div>
      {/* 32: Draw mode, B in the piano roll. */}
      <ToggleButton id="roll-draw" isSelected={st.rollDraw} onChange={(on) => { st.rollDraw = on; bump(); }}
        className={cx("h-ctl-sm w-fit px-2.5 border-0 rounded-2 text-sm font-medium", st.rollDraw ? "bg-accent text-white" : "bg-ctl text-text")}>
        Draw (B)
      </ToggleButton>
      </>}
      {part === "tools" && <>
      {/* 28 + Quantize: one tool at a time, on the selected notes or the whole clip. */}
      <div className={grid}>
        <span className={rowLabel}>Tool</span>
        <Select id="note-tool" label="Note tool" small className="w-fit" value={tool} options={TOOLS} onChange={(v) => setTool(v as Tool)} />
        {(tool === "arpeggiate" || (tool === "quantize" && !set.groove)) && <>
          <span className={rowLabel}>{tool === "quantize" ? "Grid" : "Rate"}</span>
          <Select id="tool-grid" label="Grid" small className="w-fit" value={String(set.grid)} options={GRIDS} onChange={(v) => put("grid", Number(v))} />
        </>}
        {tool === "quantize" && <>
          {/* 55: a groove heard in a reference (togeda music --groove-to): its 16ths' timing and accents. */}
          <span className={rowLabel}>Groove</span>
          <Select id="tool-groove" label="Groove" small className="w-fit" value={set.groove?.name ?? "none"}
            options={[{ id: "none", label: "None (the grid)" }, ...model.grooves().map((g) => ({ id: g.name, label: g.name }))]}
            onChange={(v) => put("groove", v === "none" ? null : model.grooves().find((g) => g.name === v) ?? null)} />
          {set.groove && <>
            <span className={rowLabel}>Feel</span>
            <span className="flex items-center gap-1"><Num id="tool-feel" label="Velocity toward the groove's accents, percent" value={Math.round((set.feel ?? 0) * 100)} min={0} max={100} onSet={(v) => put("feel", v / 100)} /> %</span>
          </>}
          <span className={rowLabel}>Strength</span>
          <span className="flex items-center gap-1"><Num id="tool-strength" label="Strength, percent" value={Math.round(set.strength! * 100)} min={0} max={100} onSet={(v) => put("strength", v / 100)} /> %</span>
          {!set.groove && <>
            <span className={rowLabel}>Swing</span>
            <span className="flex items-center gap-1"><Num id="tool-swing" label="Swing, percent" value={Math.round(set.swing! * 100)} min={0} max={100} onSet={(v) => put("swing", v / 100)} /> %</span>
          </>}
        </>}
        {tool === "strum" && <>
          <span className={rowLabel}>Spread</span>
          <Select id="tool-amount" label="Time between a chord's notes" small className="w-fit" value={String(Math.abs(set.amount!))} options={SHORT} onChange={(v) => put("amount", Math.sign(set.amount! || 1) * Number(v))} />
          <span className={rowLabel}>Way</span>
          <Seg role="radiogroup" aria-label="Strum direction" className="w-fit">
            {[1, -1].map((d) => <button key={d} type="button" role="radio" aria-checked={Math.sign(set.amount!) === d} className={cx(segItemSm, Math.sign(set.amount!) === d && segOn)}
              onClick={() => put("amount", d * Math.abs(set.amount!))}>{d > 0 ? "Up" : "Down"}</button>)}
          </Seg>
        </>}
        {tool === "arpeggiate" && <>
          <span className={rowLabel}>Order</span>
          <Select id="tool-style" label="Arpeggio order" small className="w-fit" value={set.style!} onChange={(v) => put("style", v)}
            options={[{ id: "up", label: "Up" }, { id: "down", label: "Down" }, { id: "updown", label: "Up and Down" }, { id: "random", label: "Random" }]} />
        </>}
        {tool === "ornament" && <>
          <span className={rowLabel}>Kind</span>
          <Select id="tool-kind" label="Ornament" small className="w-fit" value={set.kind!} onChange={(v) => put("kind", v)}
            options={[{ id: "flam", label: "Flam" }, { id: "grace", label: "Grace Note" }]} />
          <span className={rowLabel}>Before</span>
          <Select id="tool-before" label="How far before" small className="w-fit" value={String(set.amount)} options={SHORT} onChange={(v) => put("amount", Number(v))} />
        </>}
        {tool === "spread" && <>
          <span className={rowLabel}>Of</span>
          <Select id="tool-of" label="Which value to spread" small className="w-fit" value={set.of!} onChange={(v) => put("of", v)}
            options={[{ id: "velocity", label: "Velocity" }, { id: "chance", label: "Chance" }]} />
          <span className={rowLabel}>Width</span>
          <span className="flex items-center gap-1.5"><Num id="tool-width" label="Width: 100 as they are, below squeezes them together, above spreads them out" value={set.width!} min={0} max={400} onSet={(v) => put("width", v)} /> %</span>
          <span className={rowLabel}>Shift</span>
          <Num id="tool-shift" label={set.of === "chance" ? "Shift every chance, %" : "Shift every velocity"} value={set.shift!} min={-127} max={127} onSet={(v) => put("shift", v)} />
          <span className={rowLabel}>Scatter</span>
          <Num id="tool-scatter" label="Scatter: each note moves up to this far at random" value={set.scatter!} min={0} max={100} onSet={(v) => put("scatter", v)} />
        </>}
        {tool === "velocity" && <>
          <span className={rowLabel}>From</span>
          <Num id="tool-from" label="Velocity at the first note" value={set.from!} min={1} max={127} onSet={(v) => put("from", v)} />
          <span className={rowLabel}>To</span>
          <Num id="tool-to" label="Velocity at the last note" value={set.to!} min={1} max={127} onSet={(v) => put("to", v)} />
        </>}
      </div>
      <Push small primary data-tool-apply isDisabled={!edit || !target.length} onPress={() => apply()} className="w-fit">
        {picked.length ? `Apply to ${picked.length} Note${picked.length === 1 ? "" : "s"}` : "Apply to All Notes"}
      </Push>
      {tool === "connect" && <span className="text-text2 text-xs leading-[1.35]">Each note lasts until the next one starts.</span>}
      </>}
      {part === "notes" && <>
      {/* 63, 64: Bitwig's Operators on the selected notes: repeats, and which loop passes they play on. */}
      {picked.length > 0 && <div className={grid}>
        <span className={rowLabel}>Repeats</span>
        <span className="flex items-center gap-1">
          <Select id="op-repeats" label="Repeats inside each note" small className="w-fit" value={String(common((n) => n.op?.rp ?? 1))}
            options={[{ id: "1", label: "Off" }, ...[2, 3, 4, 6, 8, 12, 16].map((k) => ({ id: String(k), label: `${k}×` })), { id: "mixed", label: "Mixed", disabled: true }]}
            onChange={(v) => setOps("Repeats", (o) => ({ ...o, rp: Number(v) > 1 ? Number(v) : undefined }))} />
          <Select id="op-curve" label="Repeats speed up or slow down" small className="w-fit" value={String(common((n) => n.op?.rc ?? 0))}
            options={[{ id: "-0.6", label: "Slower" }, { id: "0", label: "Even" }, { id: "0.6", label: "Faster" }, { id: "mixed", label: "Mixed", disabled: true }]}
            onChange={(v) => setOps("Repeat Curve", (o) => ({ ...o, rc: Number(v) || undefined }))} />
        </span>
        <span className={rowLabel}>Plays</span>
        <Select id="op-plays" label="Which loop passes the notes play on" small className="w-fit" value={common((n) => playsOf(n.op))}
          options={[...PLAYS.map((x) => ({ id: x.id, label: x.label })), { id: "mixed", label: "Mixed", disabled: true }]}
          onChange={(v) => setOps("Plays On", (o) => { const x = PLAYS.find((p) => p.id === v)!; return { ...o, oc: x.oc, rec: x.rec }; })} />
      </div>}
      {/* 41: Pitch and Time, one click each, on the same notes. */}
      <div className="flex flex-wrap gap-1 mt-1" role="group" aria-label="Pitch and Time">
        {UTILITIES.map((u) => (
          <Push key={u.label} small data-util={u.label} isDisabled={!edit || !target.length || (u.id === "fit" && !scale)} onPress={() => apply(u.id, u.set ?? {}, u.label === "×2" ? "Stretch ×2" : u.label === "÷2" ? "Stretch ÷2" : u.label)}>{u.label}</Push>
        ))}
      </div>
      <span className="flex items-center gap-1">
        <Push small data-util="length" isDisabled={!edit || !target.length} onPress={() => apply("length", { length: len }, "Set Length")}>Set Length</Push>
        <Select id="util-length" label="Length for every note" small className="w-fit" value={String(len)} options={GRIDS} onChange={(v) => setLen(Number(v))} />
      </span>
      </>}
    </div>
  );
}

const NAMES: Record<string, number> = { C: 0, D: 2, E: 4, F: 5, G: 7, A: 9, B: 11 };
/** "C3", "F#2", "Bb1" or a MIDI number (C3 is 60). */
export function parsePitch(s: string): number | null {
  const t = s.trim().replace("♯", "#").replace("♭", "b");
  if (/^\d+$/.test(t)) return Number(t);
  const m = /^([A-Ga-g])([#b]?)(-?\d+)$/.exec(t);
  if (!m) return null;
  return NAMES[m[1].toUpperCase()] + (m[2] === "#" ? 1 : m[2] === "b" ? -1 : 0) + (Number(m[3]) + 2) * 12;
}

/**
 * The selected notes' values, typed or dragged (Leo 2026-11-29, pick 75, Bitwig's Inspector): a typed Pitch, Length,
 * Velocity or Chance goes to every selected note, a drag or arrow moves them all by as much; Start moves the
 * selection so its first note starts there. "Mixed" when the notes differ. Each change is one Undo step.
 */
function Selected({ c, picked }: { c: Clip; picked: Note[] }) {
  const app = useApp();
  const { model, canEdit, undo, ui } = app;
  const edit = canEdit();
  const lead = [...picked].sort((a, b) => a.t - b.t || b.p - a.p)[0];
  const shift = c.span.s - c.span.o / model.midiFramesPerTick();
  const mixed = (f: (n: Note) => number) => new Set(picked.map(f)).size > 1;
  const put = (name: string, f: (n: Note) => Note) => {
    if (!edit) return;
    undo.step(name, () => { model.editNotes(c.id, { put: picked.map(f) }); });
    ui.bump(); app.act.invalidate();
  };
  const tpb = model.ticksPerBar(), beat = (PPQ * 4) / model.sig()[1];
  const cls = "w-[76px] h-ctl-sm bg-lane border-0 rounded-2 px-2 text-sm tabular-nums shadow-[inset_0_0_0_1px_var(--color-seg)] disabled:opacity-40";
  const lo = Math.min(...picked.map((n) => n.p)), hi = Math.max(...picked.map((n) => n.p));
  const t0 = Math.min(...picked.map((n) => n.t));
  const vel = (n: Note) => n.v, ch = (n: Note) => Math.round((n.c ?? 1) * 100);
  return (
    <div className={grid} id="note-values" data-count={picked.length}>
      <span className="col-span-2 text-sm text-text">Selected · {picked.length === 1 ? "1 note" : `${picked.length} notes`}</span>
      <span className={rowLabel}>Pitch</span>
      <ScrubField id="note-pitch" label="Pitch of the selected notes" value={lead.p} mixed={mixed((n) => n.p)} digits={0} min={0} max={127} step={1} fine={1} perPx={0.15}
        format={(v) => noteName(Math.round(v))} parse={parsePitch} disabled={!edit} className={cls}
        onSet={(v) => { const d = Math.max(-lo, Math.min(127 - hi, v - lead.p)); if (d) put("Transpose Notes", (n) => ({ ...n, p: n.p + d })); }}
        onType={(v) => put("Change Pitch", (n) => ({ ...n, p: v }))} />
      <span className={rowLabel}>Start</span>
      <ScrubField id="note-start" label="Start of the selected notes" value={lead.t + shift} digits={0} min={Math.max(0, shift)} max={shift + PPQ * 4 * 1024} step={PPQ / 4} fine={PPQ / 16} perPx={PPQ / 32} dragStep={PPQ / 4}
        format={(v) => model.barsText(v)} parse={(t) => model.parseBarsText(t)} disabled={!edit} className={cls}
        onSet={(v) => { const d = Math.max(-t0, Math.round(v - shift - lead.t)); if (d) put("Move Notes", (n) => ({ ...n, t: n.t + d })); }} />
      <span className={rowLabel}>Length</span>
      <ScrubField id="note-length" label="Length of the selected notes" value={lead.d} mixed={mixed((n) => n.d)} digits={0} min={1} max={PPQ * 4 * 1024} step={PPQ / 4} fine={PPQ / 16} perPx={PPQ / 32} dragStep={PPQ / 16}
        format={(v) => fmtBars(v, tpb, beat, true)} parse={(t) => parseBars(t, tpb, beat, true)} disabled={!edit} className={cls}
        onSet={(v) => { const d = Math.round(v - lead.d); if (d) put("Change Note Length", (n) => ({ ...n, d: Math.max(1, n.d + d) })); }}
        onType={(v) => put("Change Note Length", (n) => ({ ...n, d: Math.max(1, Math.round(v)) }))} />
      <span className={rowLabel}>Velocity</span>
      <ScrubField id="note-velocity" label="Velocity of the selected notes" value={lead.v} mixed={mixed(vel)} digits={0} min={1} max={127} step={1} fine={1} perPx={0.5}
        disabled={!edit} className={cls}
        onSet={(v) => { const d = v - lead.v; if (d) put("Change Velocity", (n) => ({ ...n, v: Math.max(1, Math.min(127, n.v + d)) })); }}
        onType={(v) => put("Change Velocity", (n) => ({ ...n, v }))} />
      <span className={rowLabel}>Chance</span>
      <ScrubField id="note-chance" label="Chance of the selected notes" value={ch(lead)} mixed={mixed(ch)} digits={0} min={0} max={100} step={1} fine={1} perPx={0.5}
        format={(v) => `${Math.round(v)} %`} parse={(t) => { const n = Number(t.replace("%", "").trim()); return Number.isFinite(n) ? n : null; }} disabled={!edit} className={cls}
        onSet={(v) => { const d = v - ch(lead); if (d) put("Change Chance", (n) => ({ ...n, c: Math.max(0, Math.min(100, ch(n) + d)) / 100 })); }}
        onType={(v) => put("Change Chance", (n) => ({ ...n, c: v / 100 }))} />
    </div>
  );
}
