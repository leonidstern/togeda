// The wheel over a knob, fader or send (rough list: every control turns with
// it). The listener isn't passive, so the panel or header list under it
// doesn't scroll too (main.tsx skips wheels already taken). Each turn is
// heard live and written once it pauses, so it's one undo step.

import { useEffect, useRef } from "react";

const PAUSE_MS = 400;

/**
 * `next(v, notches, fine)` gives the value after a turn of `notches` (a
 * mouse notch is 1, a trackpad moves in fractions; Shift for fine), and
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
      if (c.off || !d || (!e.shiftKey && Math.abs(e.deltaX) > Math.abs(e.deltaY))) return;
      e.preventDefault();
      const notches = e.deltaMode === 0 ? -d / 100 : -Math.sign(d);
      live = c.next(live ?? c.value, notches, e.shiftKey);
      c.apply(live, false);
      clearTimeout(timer);
      timer = window.setTimeout(() => { const v = live; live = null; if (v !== null) cb.current.apply(v, true); }, PAUSE_MS);
    };
    el.addEventListener("wheel", wheel, { passive: false });
    return () => { el.removeEventListener("wheel", wheel); clearTimeout(timer); };
  }, []);
  return ref;
}
