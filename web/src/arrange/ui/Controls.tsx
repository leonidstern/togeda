// Fader drags and the wheel, as in a DAW, for the Session View's strips
// (Session.tsx). Drags are heard live and written once on release (CD-31,
// ENG-113): the slider's onChange sets the live value, onChangeEnd commits it.

import { dbToPos, posToDb } from "../values";
import { dragEnded, dragStarted } from "../drags";
import { useApp } from "./ctx";
import { fineKey, useWheel } from "./wheel";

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
      pos = Math.max(0, Math.min(1, pos + ((axis === "x" ? at - last : last - at) / len) * (fineKey(e) ? 0.2 : 1)));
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

/** The wheel over a fader: a notch moves 2 % of its travel (Shift: 0.5 %). */
export function useFaderWheel(id: string, db: number) {
  const { act, canEdit } = useApp();
  return useWheel<HTMLDivElement>(dbToPos(db), (p, n, f) => Math.max(0, Math.min(1, p + n * (f ? 0.005 : 0.02))),
    (p, commit) => act.volume(id, posToDb(p), commit), !canEdit());
}
