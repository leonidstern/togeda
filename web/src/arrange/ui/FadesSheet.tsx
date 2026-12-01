// The Fades dialog (Cmd+F, Pro Tools' Fades; Leo's pick 5, 2026-10-28):
// fade in, fade out and crossfades for the selected clips or range, with
// their lengths, shapes and the crossfade's place and link, and presets saved
// to the account (../fadePresets.ts). main.tsx applies them in one undo step.

import { useState } from "react";
import { Form } from "react-aria-components";
import { useSignal } from "../../ui/store";
import { Checkbox, cx, fieldClass, Push, Select, Sheet } from "../../ui/kit";
import { fadeGain, type FadeShape } from "../model";
import { FADE_SHAPES, shapeId, type FadeSettings, type XfLink, type XfPlace } from "../fadePresets";
import { ScrubField } from "./ScrubField";
import { useApp } from "./ctx";

export function FadesSheet() {
  const app = useApp();
  useSignal(app.ui);
  useSignal(app.selTime); // a time selection being dragged out
  const info = app.fades.info();
  return (
    <Sheet isOpen={!!info} onOpenChange={(o) => { if (!o) app.fades.close(); }} id="fades" label="Fades" className="w-[min(480px,calc(100vw-32px))] px-5 pt-[18px] pb-4">
      {info && <FadesBody info={info} />}
    </Sheet>
  );
}

const PLACES: { id: XfPlace; label: string }[] = [
  { id: "before", label: "Ending at the Edit" }, { id: "center", label: "Centered on the Edit" }, { id: "after", label: "Starting at the Edit" },
];
const LINKS: { id: XfLink; label: string }[] = [
  { id: "auto", label: "Automatic" }, { id: "eqp", label: "Equal Power" }, { id: "lin", label: "Equal Gain" },
];

function FadesBody({ info }: { info: NonNullable<ReturnType<ReturnType<typeof useApp>["fades"]["info"]>> }) {
  const { fades } = useApp();
  const [v, setV] = useState<FadeSettings>(info.start);
  const [error, setError] = useState("");
  const [naming, setNaming] = useState<string | null>(null);
  const presets = fades.presets();
  const shapes = (s: FadeShape) => shapeId(s) === "curve" ? [...FADE_SHAPES, { id: "curve", label: "Curved (as drawn)", shape: s }] : FADE_SHAPES;
  const shapeOf = (id: string, was: FadeShape) => FADE_SHAPES.find((x) => x.id === id)?.shape ?? was;
  const row = "grid grid-cols-[104px_auto_auto_1fr] items-center gap-2";
  const what = [info.clips === 1 ? "1 clip" : `${info.clips} clips`, info.edits ? `${info.edits === 1 ? "1 edit" : `${info.edits} edits`} where clips meet` : ""].filter(Boolean).join(", ");
  const ms = (id: string, label: string, value: number, on: boolean, set: (n: number) => void) => (
    <span className="flex items-center gap-1.5 text-sm">
      <ScrubField id={id} label={label} value={value} digits={0} min={0} max={10_000} step={10} fine={1} disabled={!on} onSet={set}
        className="w-[52px] h-ctl-sm bg-page border-0 rounded-2 px-2 text-sm shadow-[inset_0_0_0_1px_var(--color-fill-2)] focus:shadow-[inset_0_0_0_1px_rgba(255,255,255,0.3)] disabled:opacity-40" />
      ms
    </span>
  );
  const pick = (name: string) => { const p = presets.find((x) => x.name === name); if (p) setV(structuredClone(p.v)); };
  return (
    <Form className="flex flex-col gap-3" onSubmit={(e) => { e.preventDefault(); const r = fades.apply(v); if (!r.ok) setError(r.text); }}>
      <h2 className="m-0 text-title font-medium">Fades</h2>
      <p className="m-0 -mt-1.5 text-fg-2 text-sm">{info.range ? `The selection: ${what}.` : `${what}.`}</p>
      <div className={row}>
        <Checkbox id="fades-in" isSelected={v.fin.on} onChange={(on) => setV({ ...v, fin: { ...v.fin, on } })}>Fade In</Checkbox>
        {ms("fades-in-ms", "Fade in length, ms", v.fin.ms, v.fin.on, (n) => setV({ ...v, fin: { ...v.fin, ms: n } }))}
        <Curve shape={v.fin.shape} rising on={v.fin.on} />
        <Select id="fades-in-shape" label="Fade in shape" isDisabled={!v.fin.on} value={shapeId(v.fin.shape)} options={shapes(v.fin.shape)}
          onChange={(id) => setV({ ...v, fin: { ...v.fin, shape: shapeOf(id, v.fin.shape) } })} />
      </div>
      <div className={row}>
        <Checkbox id="fades-out" isSelected={v.fout.on} onChange={(on) => setV({ ...v, fout: { ...v.fout, on } })}>Fade Out</Checkbox>
        {ms("fades-out-ms", "Fade out length, ms", v.fout.ms, v.fout.on, (n) => setV({ ...v, fout: { ...v.fout, ms: n } }))}
        <Curve shape={v.fout.shape} on={v.fout.on} />
        <Select id="fades-out-shape" label="Fade out shape" isDisabled={!v.fout.on} value={shapeId(v.fout.shape)} options={shapes(v.fout.shape)}
          onChange={(id) => setV({ ...v, fout: { ...v.fout, shape: shapeOf(id, v.fout.shape) } })} />
      </div>
      <div className={row}>
        <Checkbox id="fades-xf" isSelected={v.xf.on} isDisabled={!info.edits} onChange={(on) => setV({ ...v, xf: { ...v.xf, on } })}>Crossfades</Checkbox>
        {info.range ? <span className="col-span-2 text-fg-2 text-sm">Across the selection</span>
          : <>{ms("fades-xf-ms", "Crossfade length, ms", v.xf.ms, v.xf.on && !!info.edits, (n) => setV({ ...v, xf: { ...v.xf, ms: n } }))}<span /></>}
        <Select id="fades-xf-link" label="Crossfade link" isDisabled={!v.xf.on || !info.edits} value={v.xf.link} options={LINKS}
          onChange={(id) => setV({ ...v, xf: { ...v.xf, link: id as XfLink } })} />
      </div>
      {!info.range && <div className={row}>
        <span className="text-fg-2 text-sm">Crossfade place</span>
        <Select id="fades-xf-place" label="Crossfade place" className="col-span-3" isDisabled={!v.xf.on || !info.edits} value={v.xf.place} options={PLACES}
          onChange={(id) => setV({ ...v, xf: { ...v.xf, place: id as XfPlace } })} />
      </div>}
      <p className="m-0 text-fg-2 text-xs leading-[1.45]">
        {info.edits ? "Automatic link: equal gain across a cut in one recording, where both sides are the same sound, and equal power between different audio. " : "No clips meet in the selection, so there's nothing to crossfade. "}
        An end that is a crossfade keeps it.
      </p>
      <div className="flex items-center gap-2 border-t border-edge pt-3">
        <span className="text-fg-2 text-sm">Preset</span>
        {naming === null ? <>
          <Select id="fades-preset" label="Fades preset" className="flex-1" value="" isDisabled={!presets.length}
            options={[{ id: "", label: presets.length ? "Choose a Preset" : "No Presets Yet", disabled: true }, ...presets.map((p) => ({ id: p.name, label: p.name }))]}
            onChange={pick} />
          <Push id="fades-save-preset" onPress={() => setNaming("")}>Save as Preset…</Push>
        </> : <>
          <input id="fades-preset-name" autoFocus aria-label="Preset name" placeholder="Preset name" value={naming} maxLength={40}
            onChange={(e) => setNaming(e.target.value)} className={cx(fieldClass, "flex-1")}
            onKeyDown={(e) => { if (e.key === "Enter") { e.preventDefault(); if (naming.trim()) { fades.savePreset(naming, v); setNaming(null); } } if (e.key === "Escape") { e.preventDefault(); e.stopPropagation(); setNaming(null); } }} />
          <Push onPress={() => setNaming(null)}>Cancel</Push>
          <Push id="fades-preset-ok" primary isDisabled={!naming.trim()} onPress={() => { fades.savePreset(naming, v); setNaming(null); }}>Save</Push>
        </>}
      </div>
      {presets.length > 0 && naming === null && <div className="flex flex-wrap gap-1.5 -mt-1">
        {presets.map((p) => (
          <span key={p.name} className="inline-flex items-center h-ctl-sm rounded-2 bg-fill-3 text-sm">
            <button type="button" className="px-2 h-full border-0 bg-transparent text-fg" onClick={() => pick(p.name)}>{p.name}</button>
            <button type="button" aria-label={`Delete preset ${p.name}`} className="px-1.5 h-full border-0 border-l border-edge bg-transparent text-fg-2" onClick={() => fades.deletePreset(p.name)}>Delete</button>
          </span>
        ))}
      </div>}
      {error && <p role="alert" className="m-0 text-danger text-sm">{error}</p>}
      <div className="flex justify-end gap-2 mt-1">
        <Push data-cancel onPress={() => fades.close()}>Cancel</Push>
        <Push type="submit" primary id="fades-ok">Apply</Push>
      </div>
    </Form>
  );
}

/** The fade's curve, drawn as the engine plays it (model.ts fadeGain). */
function Curve({ shape, rising, on }: { shape: FadeShape; rising?: boolean; on: boolean }) {
  const pts = Array.from({ length: 25 }, (_, i) => {
    const u = i / 24, g = fadeGain(shape, rising ? u : 1 - u);
    return `${(u * 40).toFixed(1)},${(18 - g * 16).toFixed(1)}`;
  }).join(" ");
  return (
    <svg viewBox="0 0 40 20" className={cx("w-10 h-5 flex-none", !on && "opacity-40")} aria-hidden="true">
      <rect x="0" y="0" width="40" height="20" rx="1" className="fill-page" />
      <polyline points={pts} fill="none" className="stroke-accent" strokeWidth="1" />
    </svg>
  );
}
