// Sends on a mixer strip (ENG-24, PUX-228): one knob per return track, from
// -inf to 0 dB, and a letter under it that switches the send pre- or
// post-fader. Drags are heard live and written once on release (CD-31),
// like the faders.

import { useRef } from "react";
import { ToggleButton } from "react-aria-components";
import { cx } from "../../ui/kit";
import { returnLetter, sendKey, SEND_OFF_DB, type Track } from "../model";
import { dbToPos, fmtDb, posToDb } from "../values";
import { dragEnded, dragStarted } from "../drags";
import { useApp } from "./ctx";

// Knob travel 0..1 is the fader law's -inf..0 dB part.
const toKnob = (db: number) => dbToPos(Math.min(0, db)) / 0.8;
const fromKnob = (v: number) => (v <= 0.001 ? SEND_OFF_DB : posToDb(Math.min(1, v) * 0.8));

/** As tall as a row of sends, on strips without any (returns, master), and on
 * every strip before the first return, so adding one moves no fader (R1). */
export function SendsRoom() {
  return <div className="sends-room h-[44px] flex-none" aria-hidden="true" />;
}

export function Sends({ t }: { t: Track }) {
  const { model, st, act, canEdit } = useApp();
  const returns = model.returns();
  if (!returns.length || t.kind !== "audio") return <SendsRoom />;
  return (
    <div className="sends h-[44px] flex-none flex gap-[3px] justify-center" role="group" aria-label={`Sends of ${t.name}`}>
      {returns.map((r, i) => {
        const s = t.sends[r.id];
        const db = st.liveVol.get(sendKey(t.id, r.id)) ?? s?.[0] ?? SEND_OFF_DB;
        const pre = s?.[1] ?? false;
        const letter = returnLetter(i);
        return (
          <div key={r.id} className="flex flex-col items-center gap-px">
            <SendKnob track={t.id} ret={r.id} db={db} label={`Send ${letter} (${r.name})`} />
            <ToggleButton data-send-pre={`${t.id}|${r.id}`} isSelected={pre} isDisabled={!canEdit()}
              aria-label={`Send ${letter} pre-fader`} onChange={(on) => act.sendPre(t.id, r.id, on)}
              className="relative before:absolute before:-inset-x-[2px] before:-inset-y-[3px] before:content-[''] w-[18px] h-3 border-0 rounded-[3px] p-0 text-[9px] leading-3 font-semibold bg-transparent text-text3 data-selected:bg-accent data-selected:text-white disabled:opacity-40">
              {letter}
            </ToggleButton>
            <span className="text-[8px] leading-[10px] text-text3 tabular-nums whitespace-nowrap">{db <= -60 ? "off" : Math.round(db)}</span>
          </div>
        );
      })}
    </div>
  );
}

/** Drag up or down (Shift for fine), arrow keys, double-click to turn off. */
function SendKnob({ track, ret, db, label }: { track: string; ret: string; db: number; label: string }) {
  const { act, canEdit } = useApp();
  const live = useRef<number | null>(null);
  const v = toKnob(db);
  const set = (k: number, commit: boolean) => act.send(track, ret, fromKnob(Math.max(0, Math.min(1, k))), commit);
  const on = db > -60;
  return (
    <span data-send={`${track}|${ret}`} role="slider" tabIndex={0} aria-label={label} aria-valuemin={0} aria-valuemax={1}
      aria-valuenow={Math.round(v * 100) / 100} aria-valuetext={fmtDb(db)} aria-disabled={!canEdit()}
      data-info={`${label}: ${fmtDb(db)}. Drag up or down, double-click to turn off.`} className="touch-none relative before:absolute before:-inset-[3px] before:content-['']"
      onPointerDown={(ev) => {
        if (!canEdit() || ev.button !== 0) return;
        ev.preventDefault();
        const el = ev.currentTarget;
        const y0 = ev.clientY, start = v;
        el.setPointerCapture(ev.pointerId);
        const move = (e: PointerEvent) => { live.current = start + (y0 - e.clientY) / (e.shiftKey ? 400 : 100); set(live.current, false); };
        const end = () => {
          el.removeEventListener("pointermove", move);
          el.removeEventListener("pointerup", up);
          el.removeEventListener("pointercancel", end);
          live.current = null;
          dragEnded();
        };
        const up = () => { if (live.current !== null) set(live.current, true); end(); };
        dragStarted(() => { end(); act.dropLive(sendKey(track, ret)); }); // Esc: back to where it was (N5)
        el.addEventListener("pointermove", move);
        el.addEventListener("pointerup", up);
        el.addEventListener("pointercancel", end);
      }}
      onDoubleClick={() => { if (canEdit()) set(0, true); }}
      onKeyDown={(e) => {
        if (!canEdit()) return;
        const step = e.shiftKey ? 0.01 : 0.05;
        const d = e.key === "ArrowUp" || e.key === "ArrowRight" ? step : e.key === "ArrowDown" || e.key === "ArrowLeft" ? -step : 0;
        if (!d) return;
        e.preventDefault();
        e.stopPropagation();
        set(v + d, true);
      }}>
      <svg className="knob size-[18px] flex-none block" viewBox="0 0 18 18" aria-hidden="true">
        <circle cx="9" cy="9" r="7" className="fill-none stroke-ctl [stroke-width:2]" />
        {on && <path d={arc(v)} className={cx("fill-none stroke-accent [stroke-width:2]")} />}
        <line x1="9" y1="9" x2="9" y2="3.5" transform={`rotate(${-135 + v * 270} 9 9)`} className="stroke-white [stroke-width:2] [stroke-linecap:round]" />
      </svg>
    </span>
  );
}

/** The lit part of the ring, from the knob's minimum to its value. */
function arc(v: number): string {
  const a0 = (-135 - 90) * (Math.PI / 180), a1 = (-135 + v * 270 - 90) * (Math.PI / 180);
  const p = (a: number) => `${(9 + 7 * Math.cos(a)).toFixed(2)} ${(9 + 7 * Math.sin(a)).toFixed(2)}`;
  return `M ${p(a0)} A 7 7 0 ${v * 270 > 180 ? 1 : 0} 1 ${p(a1)}`;
}
