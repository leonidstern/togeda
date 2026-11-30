// A number field that also scrubs, as in desktop DAWs (C1): drag up or down
// on it (Shift for fine), turn the wheel over it, or press Up and Down. A
// click without a drag edits the text. Enter writes it and keeps the field
// focused so the arrows go on stepping; Esc or a click elsewhere leaves it.
// With `reset`, double-click or Alt/Option-click goes back to it, as on the
// knobs and faders.
// Drags write once on release and wheel or arrow runs once they pause, so a
// gesture is one undo step.

import { useEffect, useRef, useState } from "react";
import { dragEnded, dragStarted } from "../drags";
import { fineKey } from "./wheel";

const PAUSE_MS = 500;

export function ScrubField({ id, midi, label, info, value, reset, digits, min, max, step, fine, perPx, dragStep, format, parse: read, disabled, className, onSet, onLive, onType, mixed }: {
  id: string; label: string; value: number; digits: number; min: number; max: number;
  /** What MIDI Map mode maps it to (../midi/targets.ts). */
  midi?: string;
  /** The default value: 0 dB, center, off. */
  reset?: number;
  /** The info bar's words for it, with the value and its unit (else the label). */
  info?: string;
  /** Per arrow press or wheel notch; Shift uses `fine`. A drag moves `perPx` (step/2) per pixel. */
  step: number; fine: number; perPx?: number;
  /** A drag lands on multiples of this (Shift: `fine`); by default on `fine`. */
  dragStep?: number;
  /** For values that aren't plain numbers, such as bars.beats.sixteenths. */
  format?: (n: number) => string; parse?: (s: string) => number | null;
  disabled?: boolean; className: string; onSet: (v: number) => void;
  /** Each value shown during a drag, wheel or arrow run, for settings that apply at once (no undo step), such as the loop. */
  onLive?: (v: number) => void;
  /** A typed value, when it means something else than a drag's (the piano roll's fields: typed sets every note, a drag moves them all by as much). */
  onType?: (v: number) => void;
  /** Shows "Mixed" (several notes with different values) until it's dragged or typed. */
  mixed?: boolean;
}) {
  const [text, setText] = useState<string | null>(null);
  const [live, setLive] = useState<number | null>(null);
  const ref = useRef<HTMLInputElement>(null);
  const timer = useRef(0);
  const cur = useRef({ value, live, text, onSet, onLive, onType });
  cur.current = { value, live, text, onSet, onLive, onType };
  useEffect(() => { if (document.activeElement !== ref.current) setText(null); }, [value]);

  const clamp = (n: number, g = fine) => Math.min(max, Math.max(min, Math.round(n / g) * g));
  // With onLive the value is applied as it moves, so Esc puts back the one from before the gesture.
  const orig = useRef<number | null>(null);
  const show = (n: number | null) => {
    if (n !== null && orig.current === null) orig.current = cur.current.value;
    setLive(n);
    const o = orig.current;
    if (n === null) orig.current = null;
    if (cur.current.onLive && (n ?? o) !== null) cur.current.onLive((n ?? o)!);
  };
  const parse = (s: string | null) => {
    if (s === null || s.trim() === "") return null;
    if (read) return read(s);
    const n = Number(s.replace("−", "-"));
    return Number.isFinite(n) ? n : null;
  };
  const fmt = (n: number) => (format ? format(n) : n.toFixed(digits));
  // Compared with the value from before the gesture: with onLive, `value` already follows the drag (Headers, Session).
  const commit = (n: number) => {
    clearTimeout(timer.current);
    const before = orig.current ?? cur.current.value;
    setLive(null);
    orig.current = null;
    if (n !== before) cur.current.onSet(n);
  };
  /** A typed value: onType if there is one, else as any other. */
  const typed = (n: number) => { if (cur.current.onType) { clearTimeout(timer.current); setLive(null); orig.current = null; cur.current.onType(n); } else commit(n); };
  const flush = () => { const l = cur.current.live; if (l !== null) commit(clamp(l)); };

  /** One wheel notch or arrow press: shown now, written once the run pauses. */
  const nudge = (dir: number, shift: boolean) => {
    const c = cur.current;
    const base = c.live ?? parse(c.text) ?? c.value;
    const n = clamp(base + dir * (shift ? fine : step));
    show(n);
    setText(null);
    clearTimeout(timer.current);
    timer.current = window.setTimeout(() => commit(n), PAUSE_MS);
  };

  // The wheel needs a non-passive listener to keep the page from scrolling.
  useEffect(() => {
    const el = ref.current;
    if (!el || disabled) return;
    const wheel = (ev: WheelEvent) => {
      const d = ev.deltaY || ev.deltaX;
      if (!d) return;
      ev.preventDefault();
      nudge(d < 0 ? 1 : -1, fineKey(ev));
    };
    el.addEventListener("wheel", wheel, { passive: false });
    return () => el.removeEventListener("wheel", wheel);
  });
  useEffect(() => () => { clearTimeout(timer.current); flush(); }, []); // eslint-disable-line react-hooks/exhaustive-deps

  return (
    <input id={id} ref={ref} data-midi={midi} aria-label={label} data-info={info} disabled={disabled} inputMode="decimal" className={className}
      value={text ?? (mixed && live === null ? "Mixed" : fmt(live ?? value))}
      style={{ cursor: document.activeElement === ref.current ? "text" : "ns-resize" }}
      onPointerDown={(ev) => {
        const el = ev.currentTarget;
        if (disabled || ev.button !== 0) return;
        if (reset !== undefined && ev.altKey) { ev.preventDefault(); setText(null); commit(reset); el.blur(); return; }
        if (document.activeElement === el) return;
        ev.preventDefault(); // no focus and no text selection until we know it's a click
        el.setPointerCapture(ev.pointerId);
        let y = ev.clientY, acc = cur.current.value, moved = false, last = acc;
        const move = (e: PointerEvent) => {
          if (!moved && Math.abs(e.clientY - ev.clientY) < 3) return;
          if (!moved) { moved = true; dragStarted(() => { show(null); end(); }); }
          acc += (y - e.clientY) * (fineKey(e) ? fine : perPx ?? step / 2);
          y = e.clientY;
          acc = Math.min(max, Math.max(min, acc));
          last = clamp(acc, fineKey(e) ? fine : dragStep ?? fine);
          show(last);
        };
        const end = () => {
          el.removeEventListener("pointermove", move);
          el.removeEventListener("pointerup", up);
          el.removeEventListener("pointercancel", end);
          dragEnded();
        };
        const up = () => {
          end();
          if (moved) commit(last);
          else { el.focus(); el.setSelectionRange(el.value.length, el.value.length); } // a caret, no selected text (Leo 2026-10-27)
        };
        el.addEventListener("pointermove", move);
        el.addEventListener("pointerup", up);
        el.addEventListener("pointercancel", end);
      }}
      onDoubleClick={(e) => { if (reset === undefined || disabled) return; setText(null); cur.current.text = null; commit(reset); e.currentTarget.blur(); }}
      onChange={(e) => { setText(e.target.value); setLive(null); clearTimeout(timer.current); }}
      onBlur={() => {
        // From the ref: Esc clears it just before it blurs.
        const c = cur.current, n = parse(c.text);
        if (c.live !== null) flush();
        // Typed over Mixed, even the lead's own value sets every note (onType); else only a change counts.
        else if (n !== null && c.text !== null && (onType ? mixed || c.text !== fmt(c.value) : c.text !== fmt(c.value)) && n >= min && n <= max) typed(clamp(n));
        setText(null);
      }}
      onKeyDown={(e) => {
        e.stopPropagation();
        const el = e.currentTarget;
        if (e.key === "ArrowUp" || e.key === "ArrowDown") { e.preventDefault(); nudge(e.key === "ArrowUp" ? 1 : -1, e.shiftKey); return; }
        if (e.key === "Enter" && !e.nativeEvent.isComposing) {
          const n = live ?? parse(text);
          if (n !== null && n >= min && n <= max) { if (live === null) typed(clamp(n)); else commit(clamp(n)); }
          setText(null); // shows the value; typing starts a new text
          cur.current.text = null;
          requestAnimationFrame(() => el.select());
        }
        if (e.key === "Escape") {
          clearTimeout(timer.current);
          if (live !== null) show(null);
          setLive(null); setText(null);
          cur.current.live = null; cur.current.text = null;
          el.blur();
        }
      }} />
  );
}
