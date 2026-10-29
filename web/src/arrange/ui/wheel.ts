// The wheel over a knob, fader or send (rough list: every control turns with
// it). The listener isn't passive, so the panel or header list under it
// doesn't scroll too (main.tsx skips wheels already taken). Each turn is
// heard live and written once it pauses, so it's one undo step.

import { useEffect, useRef } from "react";
import { isMac } from "../keys";

const PAUSE_MS = 400;

// One wheel gesture (events less than GAP_MS apart) belongs to where it began.
// A side-scroll that starts on the panel keeps scrolling when a strip's fader
// slides under the pointer, instead of moving it (scenario run 2026-10-28: a
// Session View side-scroll left a -34 dB point on a track).
const GAP_MS = 250;
const gesture = { last: 0, start: null as EventTarget | null, sideways: false };
if (typeof window !== "undefined") {
  window.addEventListener("wheel", (e) => {
    const now = performance.now();
    if (now - gesture.last > GAP_MS) { gesture.start = e.target; gesture.sideways = Math.abs(e.deltaX) > Math.abs(e.deltaY); }
    gesture.last = now;
  }, { capture: true, passive: true });
}
/** Fine adjust while dragging or turning a control: Shift, or Cmd (Ctrl on Windows) as in Pro Tools. */
export const fineKey = (e: MouseEvent) => e.shiftKey || (isMac ? e.metaKey : e.ctrlKey);

/** True when this wheel event may turn the control `el`: its gesture began on it and isn't a side-scroll. */
export function wheelTurns(el: Element, e: WheelEvent): boolean {
  return !gesture.sideways && gesture.start instanceof Node && el.contains(gesture.start) && Math.abs(e.deltaY) >= Math.abs(e.deltaX);
}

/**
 * `next(v, notches, fine)` gives the value after a turn of `notches` (a
 * mouse notch is 1, a trackpad moves in fractions; Shift or Cmd for fine), and
 * `apply(v, commit)` sets it. Returns the ref for the control's element.
 */
export function useWheel<T extends HTMLElement>(value: number, next: (v: number, notches: number, fine: boolean) => number,
  apply: (v: number, commit: boolean) => void, off = false) {
  const ref = useRef<T>(null);
  const cb = useRef({ value, next, apply, off });
  cb.current = { value, next, apply, off };
  useEffect(() => {
    const el = ref.current;
    if (!el) return;
    let timer = 0, live: number | null = null;
    const wheel = (e: WheelEvent) => {
      const c = cb.current;
      // Shift turns a mouse wheel sideways on most systems.
      const d = e.deltaY || (e.shiftKey ? e.deltaX : 0);
      if (c.off || !d || (!e.shiftKey && !wheelTurns(el, e))) return;
      e.preventDefault();
      const notches = e.deltaMode === 0 ? -d / 100 : -Math.sign(d);
      live = c.next(live ?? c.value, notches, fineKey(e));
      c.apply(live, false);
      clearTimeout(timer);
      timer = window.setTimeout(() => { const v = live; live = null; if (v !== null) cb.current.apply(v, true); }, PAUSE_MS);
    };
    el.addEventListener("wheel", wheel, { passive: false });
    return () => { el.removeEventListener("wheel", wheel); clearTimeout(timer); };
  }, []);
  return ref;
}
