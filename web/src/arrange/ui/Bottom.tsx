// Bottom panel: clip inspector and takes for the focused section, or the
// mixer (Alt+M), or the plug-ins of the selected track. The Plug-ins panel
// is the bridge thread's plain HTML (../bridge/panel.ts); it gets its own
// element and draws into it.

import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { Button, ToggleButton } from "react-aria-components";
import { useSignal } from "../../ui/store";
import { Avatar, cx, Push } from "../../ui/kit";
import { MAX_RETURNS, returnLetter, type Track } from "../model";
import { fmtDb, fmtPan } from "../values";
import { Fader, Pan, panLabel } from "./Controls";
import { useApp } from "./ctx";
import { auditionBtn } from "./Headers";
import { Sends } from "./Sends";
import "../bridge/panel.css";

const bottom = "h-[220px] flex-none flex border-t border-line";
const emptyCls = "empty flex-1 grid place-items-center text-text3";

export function Bottom() {
  const { ui, st } = useApp();
  useSignal(ui);
  if (st.fx && !st.mixer) return <FxHost key="fx" />;
  if (st.mixer) return <section id="bottom" key="mixer" className={cx(bottom, "mixer bg-bg gap-1.5 p-2 overflow-x-auto")}><Mixer /></section>;
  return <section id="bottom" key="clip" className={cx(bottom, "bg-side")}><Inspector /><Takes /></section>;
}

function Inspector() {
  const { model, st, act, canEdit, trackColor, fmtPos, audioState } = useApp();
  const ids = st.selection.map((k) => k.split("@")[0]);
  const c = ids.length === 1 ? model.clips().find((x) => x.id === ids[0]) : undefined;
  const box = "inspector w-[260px] flex-none px-3.5 py-3 border-r border-line flex flex-col gap-2.5";
  if (!c) return <div className={box}><div className={emptyCls}>{st.selection.length > 1 ? `${st.selection.length} clips selected` : "Select a clip to see its details."}</div></div>;
  const t = model.tracks().find((x) => x.id === c.span.t);
  const len = model.lengthTicks(c);
  return (
    <div className={box}>
      <h3 className="m-0 text-[13px] font-semibold flex items-center gap-[7px]">
        <span className="dot size-2 rounded-[3px] flex-none" style={{ background: t ? trackColor(t) : "#888" }} />{c.name}
      </h3>
      <div className="form grid grid-cols-[64px_1fr] gap-x-2 gap-y-1.5 text-[12px] items-center [&>span:nth-child(odd)]:text-text2 [&>span:nth-child(odd)]:text-right">
        <span>Track:</span><span>{t?.name ?? ""}</span>
        <span>Gain:</span><span><GainField key={c.id} db={c.gainDb} disabled={!canEdit()} onSet={act.clipGain} /> dB</span>
        <span>Start:</span><span>{fmtPos(c.span.s)}</span>
        <span>Length:</span><span>{(len / model.ticksPerBar()).toFixed(2)} bars</span>
        <span>Audio:</span><span>{audioState(c.blob)}</span>
      </div>
    </div>
  );
}

function GainField({ db, disabled, onSet }: { db: number; disabled: boolean; onSet: (db: number) => void }) {
  const [v, setV] = useState<string | null>(null);
  return (
    <input id="clip-gain" aria-label="Clip gain in dB" disabled={disabled} value={v ?? db.toFixed(1)}
      className="w-[72px] bg-lane border-0 rounded-[5px] px-1.5 py-0.5 shadow-[inset_0_0_0_1px_var(--color-seg)]"
      onChange={(e) => setV(e.target.value)}
      onBlur={() => { const n = Number(v); if (v !== null && n >= -70 && n <= 24) onSet(n); setV(null); }} // PUX-70
      onKeyDown={(e) => { if (e.key === "Enter") (e.target as HTMLInputElement).blur(); }} />
  );
}

function Takes() {
  const { model, st, act, canEdit, personColor } = useApp();
  const focus = st.takeFocus;
  const ft = focus && model.tracks().find((t) => t.id === focus.track);
  const sec = ft && model.sections().find((s) => s.key === focus.section);
  const box = "takes flex-1 min-w-0 px-3.5 py-3 flex flex-col gap-1 overflow-y-auto";
  if (!ft || !sec || !ft.lanes.length) return <div className={box}><div className={emptyCls}>Click a section of a track with takes to choose a take there.</div></div>;
  const using = model.compLane(ft, sec.key);
  const range = sec.end === Infinity ? "to the end" : `bars ${Math.round(sec.start / model.ticksPerBar()) + 1}–${Math.round(sec.end / model.ticksPerBar())}`;
  return (
    <div className={box}>
      <h3 className="m-0 text-[13px] font-semibold flex items-center gap-[7px]">
        Takes for {sec.key === "all" ? ft.name : sec.name} <small className="text-text3 font-normal text-[11px]">{range}</small>
      </h3>
      {ft.lanes.map((l) => {
        const on = st.audition?.track === ft.id && st.audition.lane === l.id;
        return (
          <div key={l.id} className="take flex items-center gap-[9px] min-h-10 px-2 rounded-[7px] even:bg-white/4">
            <ToggleButton className={auditionBtn} data-audition={`${ft.id}/${l.id}`} isSelected={on} aria-label={`Audition ${l.name}`}
              onChange={() => act.audition(`${ft.id}/${l.id}`)}>
              <svg width="9" height="10" viewBox="0 0 8 9" aria-hidden="true"><path d="M1.5 0.8l6 3.7-6 3.7z" /></svg>
            </ToggleButton>
            <Avatar name={l.by} color={personColor(l.by)} size={22} className="who" />
            <span className="t flex-1 min-w-0 text-[12px] font-semibold">{l.name}{l.by ? ` · ${l.by}` : ""}
              <small className="block text-text3 font-normal text-[11px]">{l.src}</small></span>
            {l.id === using
              ? <span className="inuse text-green text-[11px] font-semibold">In Use</span>
              : <Push small data-use={`${ft.id}|${sec.key}|${l.id}`} isDisabled={!canEdit()} onPress={() => act.useTake(ft.id, sec.key, l.id)}>Use Here</Push>}
          </div>
        );
      })}
    </div>
  );
}

const tb = "tb w-6 h-[18px] border-0 rounded-[5px] p-0 bg-ctl text-[10px] font-semibold grid place-items-center";

function Mixer() {
  const { model, st, act, canEdit, trackColor } = useApp();
  const returns = model.returns();
  return (
    <>
      {model.tracks().map((t) => <Strip key={t.id} id={t.id} name={t.name} color={trackColor(t)} db={st.liveVol.get(t.id) ?? t.volumeDb} pan={st.livePan.get(t.id) ?? t.pan} t={t} />)}
      {returns.map((r, i) => <Strip key={r.id} id={r.id} name={`${returnLetter(i)} ${r.name}`} color={trackColor(r)} db={st.liveVol.get(r.id) ?? r.volumeDb} pan={st.livePan.get(r.id) ?? r.pan} t={r} />)}
      {returns.length < MAX_RETURNS && (
        <Button data-act="add-return" isDisabled={!canEdit()} onPress={act.addReturn} aria-label="New return track"
          className="add-return w-[34px] flex-none rounded-[10px] border-0 bg-head/50 text-text3 text-[11px] font-semibold [writing-mode:vertical-rl] rotate-180 hover:bg-head disabled:opacity-40">
          + Return
        </Button>
      )}
      <Strip id="master" name="Master" color="#e5e5e7" db={st.liveVol.get("master") ?? model.master().volumeDb} pan={null} />
    </>
  );
}

function Strip({ id, name, color, db, pan, t }: { id: string; name: string; color: string; db: number; pan: number | null; t?: Track }) {
  const { st, act } = useApp();
  const isReturn = t?.kind === "return";
  return (
    <div className={cx("strip-m w-[92px] flex-none rounded-[10px] bg-head flex flex-col items-center gap-[5px] px-1.5 py-[7px] relative overflow-hidden", isReturn && "return")}
      data-strip={id} onContextMenu={t ? (ev) => { ev.preventDefault(); act.trackMenu(id, ev.clientX, ev.clientY); } : undefined}>
      <span className="bar absolute inset-x-0 top-0 h-[3px]" style={{ background: color }} />
      {isReturn
        ? <Button className="nm border-0 bg-transparent p-0 text-text text-[11px] font-semibold max-w-full whitespace-nowrap overflow-hidden text-ellipsis hover:underline"
            aria-label={`${name}: plug-ins`} onPress={() => act.openFx(id)}>{name}</Button>
        : <span className="nm text-[11px] font-semibold max-w-full whitespace-nowrap overflow-hidden text-ellipsis">{name}</span>}
      {t && <Sends t={t} />}
      <div className="h-5 flex items-center gap-1">{pan !== null && <><Pan id={id} pan={pan} /><span className={panLabel}>{fmtPan(pan)}</span></>}</div>
      <div className="fz flex-1 flex gap-2.5 items-stretch">
        <div className="vmeter flex gap-0.5" data-meter={id}>
          <i className="w-[5px] bg-lane rounded-[3px] relative overflow-hidden"><b className="absolute inset-x-0 bottom-0 bg-green" /></i>
          <i className="w-[5px] bg-lane rounded-[3px] relative overflow-hidden"><b className="absolute inset-x-0 bottom-0 bg-green" /></i>
        </div>
        <Fader id={id} db={db} name={name} />
      </div>
      <span className="db text-center text-text2 text-[10px]">{fmtDb(db)}</span>
      {t && (
        <div className="flex gap-[3px]">
          <ToggleButton className={cx(tb, "mute data-selected:bg-yellow data-selected:text-ink")} data-mute={id} isSelected={t.mute} onChange={() => act.mute(id)}>M</ToggleButton>
          <ToggleButton className={cx(tb, "solo data-selected:bg-accent data-selected:text-white")} data-solo={id} isSelected={st.solo.has(id)} onChange={() => act.solo(id)}>S</ToggleButton>
        </div>
      )}
    </div>
  );
}

/** The bridge thread's Plug-ins panel draws its own HTML into this element. */
function FxHost() {
  const { ui, fxPanel, act } = useApp();
  const v = useSignal(ui);
  const ref = useRef<HTMLElement>(null);
  useLayoutEffect(() => { if (ref.current) fxPanel.render(ref.current); }, [v, fxPanel]);
  useEffect(() => {
    const el = ref.current!;
    const redraw = () => fxPanel.render(el);
    const click = (ev: MouseEvent) => { if (fxPanel.onClick(ev)) act.invalidate(); };
    const input = (ev: Event) => { if (fxPanel.onInput(ev)) redraw(); };
    const key = (ev: KeyboardEvent) => { ev.stopPropagation(); fxPanel.onKey(ev); act.invalidate(); redraw(); };
    const down = (ev: PointerEvent) => { if ((ev.target as HTMLElement).dataset.fxParam) fxPanel.setDragging(true); };
    const up = () => { fxPanel.setDragging(false); redraw(); };
    el.addEventListener("click", click);
    el.addEventListener("input", input);
    el.addEventListener("keydown", key);
    el.addEventListener("pointerdown", down);
    addEventListener("pointerup", up);
    return () => {
      el.removeEventListener("click", click);
      el.removeEventListener("input", input);
      el.removeEventListener("keydown", key);
      el.removeEventListener("pointerdown", down);
      removeEventListener("pointerup", up);
      fxPanel.reset(el);
    };
  }, [fxPanel, act]);
  return <section id="bottom" ref={ref} className={cx(bottom, "fx bg-side")} />;
}
