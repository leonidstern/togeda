// Volume and pan controls. Drags are heard live and written once on release
// (CD-31, ENG-113): the slider's onChange sets the live value, onChangeEnd
// commits it. Meters inside them are filled by the frame loop in main.ts
// ([data-vol] .m and [data-meter] b), not by React.

import { useEffect, useRef } from "react";
import { Slider, SliderThumb, SliderTrack } from "react-aria-components";
import { cx } from "../../ui/kit";
import { dbToPos, fmtDb, posToDb } from "../values";
import { dragEnded, dragStarted } from "../drags";
import { useApp } from "./ctx";

/** Volume cap: a small upright pill with a centre line (Leo 2026-10-27). */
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
