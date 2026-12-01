// Plug-in parameter knob, Ableton style (Leo 2026-10-27, mockup
// https://claude.ai/artifact/PQRDsH43JzHXEyAnH2vyPA): name above, the
// plug-in's own value text below. Drag up or down (Shift for fine), the wheel
// over it (no click first, as in Live), arrow keys, Home/End, double-click
// (or Delete) for the plug-in's default when it says one. A parameter
// with two steps is an on/off button instead. Values are 0..1 as the bridge
// sends them; a stepped parameter snaps to its steps.

import { useEffect, useRef, useState } from "react";
import { cx, nameBreaks } from "../../ui/kit";
import { fineKey, wheelTurns } from "./wheel";
import { dragEnded, dragStarted } from "../drags";

type Props = {
  name: string;
  /** What the knob shows above itself when it isn't the name (screen readers read the name). */
  label?: string;
  /** No name above (the caller shows it, as a rack's macros do). */
  noLabel?: boolean;
  /** The value beside the knob instead of under it (a rack's macro column). */
  row?: boolean;
  value: number;
  text: string;
  steps: number;
  /** The default, 0..1: double-click goes back to it. */
  def?: number;
  disabled?: boolean;
  /** What MIDI Map mode maps it to (../midi/targets.ts). */
  midi?: string;
  /** A move in progress: heard now, written to the project on end(). */
  onChange?: (v: number) => void;
  onStart?: () => void;
  /** The move is over; `keep` false: Esc or a lost pointer put the value back (onChange had the start value). */
  onEnd?: (keep?: boolean) => void;
};

const A0 = -135, SWEEP = 270, R = 11;
const clamp = (v: number) => Math.max(0, Math.min(1, v));

/**
 * The one knob drawing (plug-in knobs here, the mixer's pan and send knobs in
 * Session.tsx): a blue arc on the control grey and a short pointer. `zero` is
 * where the arc starts, 0.5 for a pan knob.
 */
export function KnobFace({ v, zero = 0, size = 26, disabled }: { v: number; zero?: number; size?: number; disabled?: boolean }) {
  const c = size / 2, r = (R * size) / 26;
  const rad = (d: number) => (d - 90) * (Math.PI / 180);
  const p = (d: number) => `${(c + r * Math.cos(rad(d))).toFixed(2)} ${(c + r * Math.sin(rad(d))).toFixed(2)}`;
  const arc = (a: number, b: number) => `M ${p(A0 + a * SWEEP)} A ${r} ${r} 0 ${(b - a) * SWEEP > 180 ? 1 : 0} 1 ${p(A0 + b * SWEEP)}`;
  return (
    <svg className="block" width={size} height={size} viewBox={`0 0 ${size} ${size}`} aria-hidden="true">
      <path d={arc(0, 1)} className="fill-none stroke-fill-3 [stroke-width:2]" />
      {Math.abs(v - zero) > 0.004 && <path d={arc(Math.min(zero, v), Math.max(zero, v))} className={cx("fill-none [stroke-width:2]", disabled ? "stroke-fill-4" : "stroke-accent")} />}
      <line x1={c} y1={c - (3 * size) / 26} x2={c} y2={c - (10 * size) / 26} transform={`rotate(${A0 + v * SWEEP} ${c} ${c})`} className="stroke-fg [stroke-width:1.5] [stroke-linecap:round]" />
    </svg>
  );
}

export function Knob({ name, label, noLabel, row, value, text, steps, def, disabled, midi, onChange, onStart, onEnd }: Props) {
  const [live, setLive] = useState<number | null>(null);
  const v = live ?? value;
  const snap = (x: number) => (steps > 2 ? Math.round(clamp(x) * (steps - 1)) / (steps - 1) : clamp(x));
  const ref = useRef<HTMLSpanElement>(null);
  const cur = useRef(v);
  cur.current = v;
  const cb = useRef({ onChange, onStart, onEnd, disabled });
  cb.current = { onChange, onStart, onEnd, disabled };

  // One move from the wheel or the keys: start, change, and end after a pause.
  const idle = useRef<ReturnType<typeof setTimeout> | null>(null);
  const nudge = (to: number) => {
    const n = snap(to);
    if (n === cur.current) return;
    if (!idle.current) cb.current.onStart?.();
    else clearTimeout(idle.current);
    setLive(n);
    cb.current.onChange?.(n);
    idle.current = setTimeout(() => { idle.current = null; setLive(null); cb.current.onEnd?.(); }, 400);
  };
  const nudgeRef = useRef(nudge);
  nudgeRef.current = nudge;

  // React's wheel handler is passive, so it can't stop the panel scrolling.
  useEffect(() => {
    const el = ref.current;
    if (!el) return;
    const wheel = (e: WheelEvent) => {
      if (cb.current.disabled || e.deltaY === 0 || !wheelTurns(el, e)) return;
      e.preventDefault();
      // A mouse notch moves a step of 2 %; a trackpad's pixels move smoothly.
      const d = e.deltaMode === 0 ? -e.deltaY / 600 : -Math.sign(e.deltaY) * 0.02;
      const step = steps > 2 ? Math.sign(d) / (steps - 1) : d * (fineKey(e) ? 0.25 : 1);
      nudgeRef.current(cur.current + step);
    };
    el.addEventListener("wheel", wheel, { passive: false });
    return () => el.removeEventListener("wheel", wheel);
  }, [steps]);
  useEffect(() => () => { if (idle.current) clearTimeout(idle.current); }, []);

  if (steps === 2) {
    const on = v >= 0.5;
    return (
      <span className="fx-k flex flex-col items-center gap-0.5 w-[52px] min-w-0">
        <span className="text-xs leading-[13px] text-fg-3 max-w-full text-center line-clamp-2 [overflow-wrap:anywhere]" data-info={name} aria-hidden="true">{nameBreaks(label ?? name)}</span>
        <button type="button" aria-pressed={on} aria-label={name} disabled={disabled}
          className={cx("min-h-4 max-w-full px-1.5 py-[2px] text-micro leading-[11px] text-center line-clamp-2 [overflow-wrap:anywhere] border", on ? "bg-accent border-accent text-white" : "bg-page border-fill-2 text-fg-2",
            disabled && "opacity-60")}
          onClick={() => { onStart?.(); onChange?.(on ? 0 : 1); onEnd?.(); }}>{text || (on ? "On" : "Off")}</button>
      </span>
    );
  }

  return (
    <span className={cx("fx-k flex items-center min-w-0", row ? "flex-row gap-1.5 w-full" : "flex-col gap-0.5 w-[52px]")}>
      {!noLabel && <span className="text-xs leading-[13px] text-fg-3 max-w-full text-center line-clamp-2 [overflow-wrap:anywhere]" data-info={name} aria-hidden="true">{nameBreaks(label ?? name)}</span>}
      <span ref={ref} data-midi={midi} role="slider" tabIndex={0} aria-label={name} aria-valuemin={0} aria-valuemax={1} aria-valuenow={Math.round(v * 1000) / 1000}
        aria-valuetext={text} aria-orientation="vertical" aria-readonly={disabled || undefined}
        className={cx("size-7 grid place-items-center rounded-2",
          disabled ? "cursor-default" : "cursor-ns-resize", "touch-pan-x")}
        onPointerDown={(ev) => {
          if (disabled || ev.button !== 0) return;
          ev.preventDefault();
          ev.currentTarget.focus();
          if (ev.altKey && def !== undefined) { nudge(def); return; } // Alt/Option-click resets, as double-click does
          const el = ev.currentTarget;
          const y0 = ev.clientY, start = cur.current;
          let moved = false;
          el.setPointerCapture(ev.pointerId);
          const stop = () => {
            el.removeEventListener("pointermove", move);
            el.removeEventListener("pointerup", up);
            el.removeEventListener("pointercancel", lost);
            dragEnded();
          };
          // Esc (or a lost pointer) puts the value back, and the drag leaves no undo step, as a fader drag does (N5).
          const cancel = () => { stop(); setLive(null); onChange?.(start); onEnd?.(false); };
          const move = (e: PointerEvent) => {
            const dy = y0 - e.clientY;
            // On touch a drag starts after a 6 px move, so a sideways swipe still scrolls.
            if (!moved && e.pointerType !== "mouse" && Math.abs(dy) < 6) return;
            if (!moved) { moved = true; onStart?.(); dragStarted(cancel); } // Cmd+Z waits for the drag (N4)
            const n = snap(start + dy / (fineKey(e) ? 600 : 150));
            setLive(n);
            onChange?.(n);
          };
          const up = () => {
            stop();
            if (moved) { setLive(null); onEnd?.(); }
          };
          const lost = () => { if (moved) cancel(); else stop(); };
          el.addEventListener("pointermove", move);
          el.addEventListener("pointerup", up);
          el.addEventListener("pointercancel", lost);
        }}
        onDoubleClick={() => { if (!disabled && def !== undefined) nudge(def); }}
        onKeyDown={(e) => {
          if (disabled) return;
          const fine = e.shiftKey ? 0.01 : 0.05;
          const step = steps > 2 ? 1 / (steps - 1) : fine;
          const to = e.key === "ArrowUp" || e.key === "ArrowRight" ? v + step : e.key === "ArrowDown" || e.key === "ArrowLeft" ? v - step
            : e.key === "PageUp" ? v + 0.2 : e.key === "PageDown" ? v - 0.2 : e.key === "Home" ? 0 : e.key === "End" ? 1 : null;
          if (to === null && def !== undefined && (e.key === "Delete" || e.key === "Backspace")) { e.preventDefault(); e.stopPropagation(); nudge(def); return; }
          if (to === null) return;
          e.preventDefault();
          e.stopPropagation();
          nudge(to);
        }}>
        <KnobFace v={v} disabled={disabled} />
      </span>
      <span className={cx("text-xs leading-[13px] tabular-nums max-w-full line-clamp-2 [overflow-wrap:anywhere]", row ? "flex-1 min-w-0 text-left" : "text-center")} data-info={text} aria-hidden="true">{text}</span>
    </span>
  );
}
