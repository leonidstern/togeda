// Volume and pan controls. Drags are heard live and written once on release
// (CD-31, ENG-113): the slider's onChange sets the live value, onChangeEnd
// commits it. Meters inside them are filled by the frame loop in main.ts
// ([data-vol] .m and [data-meter] b), not by React.

import { useEffect, useRef } from "react";
import { Slider, SliderThumb, SliderTrack } from "react-aria-components";
import { cx } from "../../ui/kit";
import { ALT } from "../keys";
import { dbToPos, fmtDb, fmtPan, posToDb } from "../values";
import { dragEnded, dragStarted } from "../drags";
import { useApp } from "./ctx";

/** Mixer fader cap: a small horizontal pill with a centre line (Leo 2026-10-27). */
const faderCap = "rounded-full bg-white shadow-[0_1px_3px_rgba(0,0,0,0.6)] w-[26px] h-[11px] grid place-items-center outline-none "
  + "after:content-[''] after:w-3 after:h-px after:bg-black/35 data-focus-visible:outline-3 data-focus-visible:outline-solid data-focus-visible:outline-accent/60";
/** Header volume cap: the same pill, upright. */
const volumeCap = "rounded-full bg-white shadow-[0_1px_3px_rgba(0,0,0,0.6)] w-[11px] h-[22px] grid place-items-center outline-none "
  + "after:content-[''] after:h-3 after:w-px after:bg-black/35 data-focus-visible:outline-3 data-focus-visible:outline-solid data-focus-visible:outline-accent/60";

/** Sets the screen reader value text, which React Aria would give as a number. */
function useValueText(text: string) {
  const ref = useRef<HTMLInputElement>(null);
  useEffect(() => { ref.current?.setAttribute("aria-valuetext", text); });
  return ref;
}

/**
 * A fader as in a DAW (F6): pressing anywhere on it doesn't jump, a drag
 * moves the value from where it was, Shift for fine, Alt/Option-click and
 * double-click reset to 0 dB. Keyboard stays with React Aria's slider.
 */
export function useFaderDrag(id: string, db: number, axis: "x" | "y") {
  const { act, canEdit } = useApp();
  return (ev: React.PointerEvent<HTMLElement>) => {
    if (ev.button !== 0) return;
    ev.stopPropagation(); // React Aria's track would jump to the pointer
    ev.preventDefault();
    if (!canEdit()) return;
    if (ev.altKey) { act.volume(id, 0, true); return; }
    const el = ev.currentTarget;
    const r = el.getBoundingClientRect();
    const len = Math.max(1, axis === "x" ? r.width : r.height);
    let pos = dbToPos(db), last = axis === "x" ? ev.clientX : ev.clientY, moved = false;
    el.setPointerCapture(ev.pointerId);
    dragStarted(() => { end(); act.dropLive(id); }); // Esc: back to where it was (N5)
    const move = (e: PointerEvent) => {
      const at = axis === "x" ? e.clientX : e.clientY;
      pos = Math.max(0, Math.min(1, pos + ((axis === "x" ? at - last : last - at) / len) * (e.shiftKey ? 0.2 : 1)));
      last = at;
      moved = true;
      act.volume(id, posToDb(pos), false);
    };
    const end = () => {
      el.removeEventListener("pointermove", move);
      el.removeEventListener("pointerup", up);
      el.removeEventListener("pointercancel", up);
      dragEnded();
    };
    const up = () => { end(); if (moved) act.volume(id, posToDb(pos), true); };
    el.addEventListener("pointermove", move);
    el.addEventListener("pointerup", up);
    el.addEventListener("pointercancel", up);
  };
}

/** Meter slider (option B, Leo 2026-10-26 19:23): the meter is the slider track. */
export function Volume({ id, db, label = "Volume" }: { id: string; db: number; label?: string }) {
  const { act, canEdit } = useApp();
  const input = useValueText(fmtDb(db));
  const drag = useFaderDrag(id, db, "x");
  return (
    <Slider aria-label={label} className="flex-1" minValue={0} maxValue={1} step={0.005} value={dbToPos(db)} isDisabled={!canEdit()}
      onChange={(p) => act.volume(id, posToDb(p), false)} onChangeEnd={(p) => act.volume(id, posToDb(p), true)}>
      <SliderTrack data-vol={id} className="vol h-3 relative rounded-md bg-lane flex flex-col justify-center gap-0.5 px-[3px] touch-none"
        onPointerDownCapture={drag} onDoubleClick={() => { if (canEdit()) act.volume(id, 0, true); }}>
        <i className="m block h-[3px] rounded-sm w-0 bg-green [&.hot]:bg-[linear-gradient(90deg,var(--color-green)_75%,var(--color-yellow)_90%,var(--color-red))]" />
        <i className="m block h-[3px] rounded-sm w-0 bg-green [&.hot]:bg-[linear-gradient(90deg,var(--color-green)_75%,var(--color-yellow)_90%,var(--color-red))]" />
        <SliderThumb inputRef={input} className={cx("k top-1/2", volumeCap)} />
      </SliderTrack>
    </Slider>
  );
}

/** Mixer strip fader: same law, vertical, with a pill cap. */
export function Fader({ id, db, name }: { id: string; db: number; name: string }) {
  const { act, canEdit } = useApp();
  const input = useValueText(fmtDb(db));
  const drag = useFaderDrag(id, db, "y");
  return (
    <Slider aria-label={`Volume ${name}`} orientation="vertical" className="flex" minValue={0} maxValue={1} step={0.005} value={dbToPos(db)} isDisabled={!canEdit()}
      onChange={(p) => act.volume(id, posToDb(p), false)} onChangeEnd={(p) => act.volume(id, posToDb(p), true)}>
      <SliderTrack data-vfader={id} className="vfader w-[22px] h-full relative flex justify-center touch-none before:content-[''] before:w-1 before:h-full before:bg-ctl before:rounded-sm"
        onPointerDownCapture={drag} onDoubleClick={() => { if (canEdit()) act.volume(id, 0, true); }}>
        <SliderThumb inputRef={input} className={cx("k left-1/2", faderCap)} />
      </SliderTrack>
    </Slider>
  );
}

/** Pan knob: drag up or down (Shift for fine), arrow keys, double-click to centre. */
export function Pan({ id, pan }: { id: string; pan: number }) {
  const { act, canEdit } = useApp();
  const live = useRef<number | null>(null);
  const set = (v: number, commit: boolean) => act.pan(id, Math.max(-1, Math.min(1, v)), commit);
  return (
    <span data-pan={id} role="slider" tabIndex={0} aria-label="Pan" aria-valuemin={-1} aria-valuemax={1} aria-valuenow={pan} aria-valuetext={fmtPan(pan)}
      aria-disabled={!canEdit()} data-info={`Pan: drag up or down (Shift: fine) · double-click or ${ALT}-click to center`} className="touch-none"
      onPointerDown={(ev) => {
        if (!canEdit() || ev.button !== 0) return;
        ev.preventDefault();
        if (ev.altKey) { set(0, true); return; } // Alt/Option-click centres, as in Logic
        const el = ev.currentTarget;
        const y0 = ev.clientY, start = pan;
        el.setPointerCapture(ev.pointerId);
        const move = (e: PointerEvent) => { live.current = start + (y0 - e.clientY) / (e.shiftKey ? 400 : 100); set(live.current, false); };
        const end = () => {
          el.removeEventListener("pointermove", move);
          el.removeEventListener("pointerup", up);
          el.removeEventListener("pointercancel", end);
          live.current = null;
          dragEnded();
        };
        const up = () => {
          if (live.current !== null) set(Math.round(Math.max(-1, Math.min(1, live.current)) * 100) / 100, true);
          end();
        };
        dragStarted(() => { end(); act.dropLive(id); }); // Esc: back to where it was (N5)
        el.addEventListener("pointermove", move);
        el.addEventListener("pointerup", up);
        el.addEventListener("pointercancel", end);
      }}
      onDoubleClick={() => { if (canEdit()) set(0, true); }}
      onKeyDown={(e) => {
        if (!canEdit()) return;
        const step = e.shiftKey ? 0.01 : 0.1;
        const d = e.key === "ArrowUp" || e.key === "ArrowRight" ? step : e.key === "ArrowDown" || e.key === "ArrowLeft" ? -step : 0;
        if (!d) return;
        e.preventDefault();
        e.stopPropagation();
        set(Math.round((pan + d) * 100) / 100, true);
      }}>
      <svg className="knob size-[18px] flex-none" viewBox="0 0 18 18" aria-hidden="true">
        <circle cx="9" cy="9" r="7" className="fill-none stroke-ctl [stroke-width:2]" />
        <line x1="9" y1="9" x2="9" y2="3.5" transform={`rotate(${pan * 135} 9 9)`} className="stroke-white [stroke-width:2] [stroke-linecap:round]" />
      </svg>
    </span>
  );
}

export const panLabel = "panv w-[26px] flex-none text-text2 text-[10px] tabular-nums whitespace-nowrap";
export const dbLabel = "db w-[46px] flex-none text-right text-text2 text-[10px] tabular-nums whitespace-nowrap";
