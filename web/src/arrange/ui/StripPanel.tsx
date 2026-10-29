// Strip Silence (Cmd+U, Pro Tools' Strip Silence window; Leo's pick 2,
// 2026-10-28): a small panel that floats over the timeline, so the preview on
// the selected clips shows while the settings change. Strip cuts the quiet
// parts out, Separate only cuts there; each is one undo step (main.tsx).

import { useEffect, useState } from "react";
import { useSignal } from "../../ui/store";
import { cx, popPanel, Push } from "../../ui/kit";
import type { StripSettings } from "../strip";
import { ScrubField } from "./ScrubField";
import { useApp } from "./ctx";

const FIELDS: { key: keyof StripSettings; label: string; unit: string; min: number; max: number; step: number; fine: number; info: string }[] = [
  { key: "db", label: "Threshold", unit: "dB", min: -96, max: 0, step: 1, fine: 0.5, info: "Audio quieter than this counts as silence" },
  { key: "silence", label: "Minimum Silence", unit: "ms", min: 0, max: 10_000, step: 10, fine: 1, info: "A quiet part shorter than this stays" },
  { key: "clip", label: "Minimum Clip", unit: "ms", min: 0, max: 10_000, step: 10, fine: 1, info: "A loud part shorter than this goes, such as a click" },
  { key: "pre", label: "Start Pad", unit: "ms", min: 0, max: 2_000, step: 5, fine: 1, info: "Kept before each loud part, so its attack stays" },
  { key: "post", label: "End Pad", unit: "ms", min: 0, max: 5_000, step: 10, fine: 1, info: "Kept after each loud part, so its tail rings out" },
];

export function StripPanel() {
  const app = useApp();
  useSignal(app.ui);
  useSignal(app.selTime); // a time selection being dragged out
  const info = app.strip.info();
  const [pos, setPos] = useState<{ x: number; y: number } | null>(null);
  useEffect(() => {
    if (!info) return;
    const esc = (e: KeyboardEvent) => { if (e.key === "Escape" && !(e.target as HTMLElement).closest?.("input")) { e.preventDefault(); e.stopPropagation(); app.strip.close(); } };
    addEventListener("keydown", esc, true);
    return () => removeEventListener("keydown", esc, true);
  }, [!!info]);
  if (!info) return null;
  const v = app.strip.settings();
  const w = 300;
  const x = pos ? Math.max(0, Math.min(pos.x, innerWidth - w)) : Math.max(0, innerWidth - w - 24), y = pos ? Math.max(0, Math.min(pos.y, innerHeight - 120)) : 140;
  const drag = (e: React.PointerEvent) => {
    if (e.button !== 0 || (e.target as HTMLElement).closest("button")) return;
    e.preventDefault();
    const x0 = e.clientX - x, y0 = e.clientY - y;
    const move = (ev: PointerEvent) => setPos({ x: ev.clientX - x0, y: ev.clientY - y0 });
    const up = () => { removeEventListener("pointermove", move); removeEventListener("pointerup", up); };
    addEventListener("pointermove", move);
    addEventListener("pointerup", up);
  };
  const what = `${info.clips === 1 ? "1 clip" : `${info.clips} clips`}${info.tracks > 1 ? ` on ${info.tracks} tracks` : ""}${info.range ? " in the selection" : ""}`;
  const result = info.waiting ? `Loading the audio of “${info.waiting}”…`
    : !info.clips ? "Select clips, or a range of time."
    : info.cut > 0.0005 ? `Strip takes out ${info.cut.toFixed(1)} s and leaves ${info.kept === 1 ? "1 clip" : `${info.kept} clips`}.`
    : `Nothing is quieter than ${v.db} dB for ${v.silence} ms here.`;
  return (
    <section id="strip-panel" aria-label="Strip Silence" className={cx("fixed z-30 flex flex-col text-sm", popPanel)} style={{ left: x, top: y, width: w }}>
      <div className="h-[26px] flex-none flex items-center gap-2 pl-2.5 pr-1 cursor-grab active:cursor-grabbing" onPointerDown={drag}>
        <span className="font-medium">Strip Silence</span>
        <span className="flex-1" />
        <Push small id="strip-close" onPress={() => app.strip.close()}>Close</Push>
      </div>
      <div className="flex flex-col gap-1.5 px-2.5 pb-2.5">
        <p className="m-0 text-text2">{what}. The dark parts go, the outlined parts stay.</p>
        <div className="grid grid-cols-[1fr_auto_22px] items-center gap-x-2 gap-y-1">
          {FIELDS.map((f) => (
            <label key={f.key} className="contents">
              <span>{f.label}</span>
              <ScrubField id={`strip-${f.key}`} label={f.label} info={f.info} value={v[f.key]} digits={f.key === "db" ? 1 : 0}
                min={f.min} max={f.max} step={f.step} fine={f.fine} onSet={(n) => app.strip.set({ ...v, [f.key]: n })} onLive={(n) => app.strip.set({ ...v, [f.key]: n })}
                className="w-[64px] h-ctl-sm bg-lane border-0 rounded-2 px-2 text-sm text-right shadow-[inset_0_0_0_1px_var(--color-seg)] focus:shadow-[inset_0_0_0_1px_rgba(255,255,255,0.3)]" />
              <span className="text-text2">{f.unit}</span>
            </label>
          ))}
        </div>
        <p id="strip-result" className="m-0 text-text2">{result}</p>
        <div className="flex justify-end gap-2 mt-0.5">
          <Push id="strip-separate" isDisabled={!info.clips || !!info.waiting} onPress={() => app.strip.apply(true)}>Separate</Push>
          <Push id="strip-go" primary isDisabled={!info.clips || !!info.waiting} onPress={() => app.strip.apply(false)}>Strip</Push>
        </div>
        <p className="m-0 text-text3 text-xs leading-[1.4]">Separate cuts at the same places and keeps everything.</p>
      </div>
    </section>
  );
}
