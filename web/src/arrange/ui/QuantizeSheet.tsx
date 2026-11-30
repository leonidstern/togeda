// Quantize Audio (gap plan step 5, Pro Tools' Beat Detective and Logic's
// audio quantize): finds the hits in the selection, from one track or all of
// them, and moves them onto the grid by cutting the audio at each hit (the
// same cuts on every track, so a drum kit stays in phase) or by warp markers.
// The timeline shows the cuts and moves while the sheet is open; main.tsx
// applies them in one undo step.

import { useEffect, useState } from "react";
import { Button, Form } from "react-aria-components";
import { useSignal } from "../../ui/store";
import { Checkbox, cx, Push, Seg, segItemSm, segOn, Select, Sheet } from "../../ui/kit";
import { PPQ, type QuantizeSettings } from "../quantize";
import { ScrubField } from "./ScrubField";
import { useApp } from "./ctx";

export function QuantizeSheet() {
  const app = useApp();
  useSignal(app.ui);
  useSignal(app.selTime); // a time selection being dragged out
  const info = app.quantize.info();
  return (
    <Sheet isOpen={!!info} onOpenChange={(o) => { if (!o) app.quantize.close(); }} id="quantize" label="Quantize Audio" side className="w-[min(460px,calc(100vw-32px))] px-5 pt-[18px] pb-4">
      {info && <QuantizeBody info={info} />}
    </Sheet>
  );
}

const GRIDS = [
  { id: String(PPQ), label: "1/4" }, { id: String(PPQ / 2), label: "1/8" }, { id: String(PPQ / 4), label: "1/16" }, { id: String(PPQ / 8), label: "1/32" },
  { id: String(PPQ / 3), label: "1/8 Triplet" }, { id: String(PPQ / 6), label: "1/16 Triplet" },
];

function QuantizeBody({ info }: { info: NonNullable<ReturnType<ReturnType<typeof useApp>["quantize"]["info"]>> }) {
  const { quantize } = useApp();
  const [v, setV] = useState<QuantizeSettings>(() => ({ ...info.start, lead: info.tracks.some((t) => t.id === info.start.lead) ? info.start.lead : null }));
  const [shown, setShown] = useState(() => quantize.preview(v));
  const [error, setError] = useState("");
  const edited = info.edits.added + info.edits.removed;
  useEffect(() => { setShown(quantize.preview(v)); setError(""); }, [v, quantize, info.edits.added, info.edits.removed]);
  // Hits are found in the background the first time a file is looked at: look again until they're in.
  useEffect(() => {
    if (!shown.waiting) return;
    const t = setTimeout(() => setShown(quantize.preview(v)), 400);
    return () => clearTimeout(t);
  }, [shown, v, quantize]);
  const row = "grid grid-cols-[132px_1fr] items-center gap-2";
  const pct = (id: string, label: string, value: number, set: (n: number) => void, on = true) => (
    <span className="flex items-center gap-1.5 text-sm">
      <ScrubField id={id} label={label} value={Math.round(value * 100)} digits={0} min={0} max={100} step={5} fine={1} disabled={!on}
        onSet={(n) => set(n / 100)} onLive={(n) => set(n / 100)}
        className="w-[52px] h-ctl-sm bg-lane border-0 rounded-2 px-2 text-sm shadow-[inset_0_0_0_1px_var(--color-seg)] focus:shadow-[inset_0_0_0_1px_rgba(255,255,255,0.3)] disabled:opacity-40" />
      %
    </span>
  );
  const slices = v.method === "slices";
  const count = shown.waiting ? `Finding the hits in “${shown.waiting}”…`
    : !shown.cuts ? "No hits found with these settings."
    : `${shown.cuts} hit${shown.cuts === 1 ? "" : "s"} found, ${shown.moving} to move.`;
  const byHand = [info.edits.added && `${info.edits.added} added`, info.edits.removed && `${info.edits.removed} taken out`].filter(Boolean).join(", ");
  return (
    <Form className="flex flex-col gap-3" onSubmit={(e) => { e.preventDefault(); const r = quantize.apply(v); if (!r.ok) setError(r.text); }}>
      <h2 className="m-0 text-title font-medium">Quantize Audio</h2>
      <p className="m-0 -mt-1.5 text-text2 text-sm">
        {info.tracks.length === 1 ? info.tracks[0].name : `${info.tracks.length} tracks`}, {info.where}.
      </p>
      <div className={row}>
        <span className="text-text2 text-sm">Method</span>
        <Seg role="radiogroup" aria-label="Quantize method" className="justify-self-start">
          {([["slices", "Slices"], ["warp", "Warp Markers"]] as const).map(([id, label]) => (
            <button key={id} type="button" role="radio" aria-checked={v.method === id} id={`quantize-${id}`}
              className={cx(segItemSm, v.method === id && segOn)} onClick={() => setV({ ...v, method: id })}>{label}</button>
          ))}
        </Seg>
      </div>
      <div className={row}>
        <span className="text-text2 text-sm">Find Hits In</span>
        <Select id="quantize-lead" label="Find hits in" value={v.lead ?? ""} small
          options={[{ id: "", label: info.tracks.length === 1 ? info.tracks[0].name : "All Tracks" }, ...(info.tracks.length > 1 ? info.tracks.map((t) => ({ id: t.id, label: t.name })) : [])]}
          onChange={(id) => setV({ ...v, lead: id || null })} />
      </div>
      <div className={row}>
        <span className="text-text2 text-sm">Grid</span>
        <Select id="quantize-grid" label="Grid" value={String(v.grid)} small options={GRIDS} onChange={(id) => setV({ ...v, grid: Number(id) })} />
      </div>
      <div className={row}>
        <span className="text-text2 text-sm">Strength</span>
        {pct("quantize-strength", "Strength, percent", v.strength, (n) => setV((x) => ({ ...x, strength: n })))}
      </div>
      <div className={row}>
        <span className="text-text2 text-sm">Swing</span>
        {pct("quantize-swing", "Swing, percent", v.swing, (n) => setV((x) => ({ ...x, swing: n })))}
      </div>
      <div className={row}>
        <span className="text-text2 text-sm">Sensitivity</span>
        {pct("quantize-sensitivity", "Sensitivity, percent", v.sensitivity, (n) => setV((x) => ({ ...x, sensitivity: n })))}
      </div>
      <div className={row}>
        <Checkbox id="quantize-fill" isSelected={slices && v.fill} isDisabled={!slices} onChange={(fill) => setV({ ...v, fill })}>Fill Gaps</Checkbox>
        <span className="flex items-center gap-1.5 text-sm text-text2">
          Crossfade
          <ScrubField id="quantize-xfade" label="Crossfade length, ms" value={v.xfadeMs} digits={0} min={0} max={50} step={1} fine={1} disabled={!slices || !v.fill}
            onSet={(n) => setV((x) => ({ ...x, xfadeMs: n }))}
            className="w-[44px] h-ctl-sm bg-lane border-0 rounded-2 px-2 text-sm text-text shadow-[inset_0_0_0_1px_var(--color-seg)] focus:shadow-[inset_0_0_0_1px_rgba(255,255,255,0.3)] disabled:opacity-40" />
          ms
        </span>
      </div>
      <p className="m-0 text-text2 text-xs leading-[1.45]">
        {slices
          ? "Cuts every selected track at the same hits and moves the pieces onto the grid, so tracks recorded together stay in phase. Fill Gaps starts each piece earlier in its audio and crossfades the cut."
          : "Puts a warp marker at each hit on every selected track and moves it onto the grid. The clips stretch between the markers; nothing is cut."}
        {" "}On the timeline, yellow lines are the hits and dark lines where they go. Click a yellow line to take a hit out, {info.alt}-click to add one. Separate cuts at the hits and moves nothing.
      </p>
      <p id="quantize-count" className="m-0 text-sm">
        {count}{byHand && ` By hand: ${byHand}. `}
        {edited > 0 && <Button id="quantize-reset-hits" className="inline p-0 border-0 bg-transparent text-accent text-sm cursor-default outline-none" onPress={() => quantize.clearEdits()}>Reset Hits</Button>}
      </p>
      {error && <p role="alert" className="m-0 text-red text-sm">{error}</p>}
      <div className="flex justify-end gap-2 mt-1">
        <Push data-cancel onPress={() => quantize.close()}>Cancel</Push>
        <Push id="quantize-separate" onPress={() => { const r = quantize.separate(v); if (!r.ok) setError(r.text); }}>Separate</Push>
        <Push type="submit" primary id="quantize-ok">Apply</Push>
      </div>
    </Form>
  );
}
