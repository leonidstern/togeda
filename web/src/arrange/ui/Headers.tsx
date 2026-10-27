// Sidebar (project audio) and the track headers left of the timeline
// (headers left: Leo 2026-10-26 19:04). Rows come from the canvas scene, so
// headers and lanes line up; the frame loop scrolls #header-rows.

import { useRef, useState } from "react";
import { Button, ToggleButton } from "react-aria-components";
import { useSignal } from "../../ui/store";
import { cx, Push } from "../../ui/kit";
import type { Row } from "../canvas";
import { dragEnded, dragStarted, fileDrag } from "../drags";
import { isMac } from "../keys";
import type { Track } from "../model";
import { fmtDb, fmtPan } from "../values";
import { dbLabel, Pan, panLabel, Volume } from "./Controls";
import { useApp } from "./ctx";

const hint = "hint text-text3 text-[11px] m-0 px-1 leading-[1.4]";

export function Sidebar() {
  const { ui, model, media, st, canEdit, act } = useApp();
  useSignal(ui);
  const used = new Map<string, string>();
  for (const c of model.clips()) if (c.blob && !used.has(c.blob)) used.set(c.blob, c.name);
  for (const f of media.local()) if (!used.has(f.hash)) used.set(f.hash, f.name);
  return (
    <aside id="sidebar" hidden={!st.sidebar} className="w-[200px] flex-none bg-side border-r border-line flex flex-col gap-1 p-2.5">
      <div className="side-head text-text3 text-[11px] font-semibold px-2 pt-1 pb-0.5">Project Audio</div>
      <div id="audio-list" className="min-h-0 overflow-y-auto">
        {used.size === 0 && <p className={hint}>No audio yet.</p>}
        {[...used.entries()].map(([hash, name]) => {
          const a = media.get(hash);
          const secs = a ? a.frames / 48000 : 0;
          return (
            <div key={hash} className="file flex items-center gap-[7px] h-[26px] px-2 rounded-md text-[12px] hover:bg-seg" draggable data-blob={hash}
              title={a ? "Drag onto a track" : "Waiting for audio"} onDragStart={(ev) => {
                ev.dataTransfer.setData("application/x-daw-blob", hash);
                ev.dataTransfer.setData("application/x-daw-name", media.name(hash) || name); // after a reload media has no name (C6)
                fileDrag.blob = hash;
              }} onDragEnd={() => { fileDrag.blob = null; }}>
              <svg width="14" height="12" viewBox="0 0 14 12" className="stroke" aria-hidden="true" style={{ stroke: a ? "#64d2ff" : "#636366" }}><path d="M1.5 5v2M4 3v6M6.5 1v10M9 3.5v5M11.5 5v2" /></svg>
              <span className="flex-1 whitespace-nowrap overflow-hidden text-ellipsis">{media.name(hash) || name}</span>
              <span className="len text-text3 text-[11px]">{a ? `${Math.floor(secs / 60)}:${String(Math.round(secs % 60)).padStart(2, "0")}` : "…"}</span>
            </div>
          );
        })}
      </div>
      {canEdit() && !!model.masterId() && model.clips().length === 0 && <Push id="demo" wide onPress={act.loadDemo}>Load Demo Song</Push>}
      <span className="flex-1" />
      <p className={cx(hint, "flex-none")}>Drag audio files onto a track. Double-click the marker strip to add a section.</p>
    </aside>
  );
}

export function Headers() {
  const app = useApp();
  useSignal(app.ui);
  const { model, act } = app;
  const rows = app.rows();
  const tracks = model.tracks();
  const byId = new Map(tracks.map((t) => [t.id, t]));
  const last = rows.at(-1);
  const [drop, setDrop] = useState<{ id: string; y: number } | null>(null);
  const rowsEl = useRef<HTMLDivElement>(null);
  const grab = useTrackDrag(app, rows, tracks, rowsEl, setDrop);
  return (
    <div id="headers" className="w-[240px] flex-none flex flex-col border-r border-line">
      <div id="headers-top" className="h-10 flex-none flex items-center gap-2 px-2.5 bg-head border-b border-line">
        <Push small id="add-track" onPress={act.addTrack}>+ Add Track</Push>
        <span id="track-count" className="text-text3 text-[11px]">{tracks.length} track{tracks.length === 1 ? "" : "s"}</span>
      </div>
      <div id="header-viewport" className="flex-1 overflow-hidden relative">
        <div id="header-rows" ref={rowsEl} className="absolute inset-x-0 top-0" style={{ height: last ? last.y + last.h : 0 }}>
          {rows.map((r) => r.kind === "master" ? <MasterRow key="master" r={r} />
            : r.kind === "lane" ? <LaneRow key={r.key} r={r} t={byId.get(r.trackId)!} />
            : <TrackRow key={r.key} r={r} t={byId.get(r.trackId)!} grab={grab} dragging={drop?.id === r.trackId} />)}
          {drop && <div id="track-drop" className="absolute inset-x-0 h-0.5 -mt-px bg-accent z-10 pointer-events-none" style={{ top: drop.y }} />}
        </div>
      </div>
    </div>
  );
}

const th = "th absolute inset-x-0 flex border-b overflow-hidden";
const strip = "strip w-1 my-[5px] ml-1 rounded-sm flex-none";

function MasterRow({ r }: { r: Row }) {
  const { model, st } = useApp();
  const db = st.liveVol.get("master") ?? model.master().volumeDb;
  return (
    <div className={cx(th, "master bg-th-master border-line")} style={{ top: r.y, height: r.h }}>
      <div className={strip} style={{ background: "#e5e5e7" }} />
      <div className="body flex-1 min-w-0 px-2 py-1.5 flex flex-row items-center gap-2">
        <span className="name text-[12px] font-semibold whitespace-nowrap overflow-hidden text-ellipsis">Master</span>
        <Volume id="master" db={db} /><span className={dbLabel}>{fmtDb(db)}</span>
      </div>
    </div>
  );
}

const playIcon = (w: number, h: number) => <svg width={w} height={h} viewBox="0 0 8 9" aria-hidden="true"><path d="M1.5 0.8l6 3.7-6 3.7z" /></svg>;
export const auditionBtn = "audition size-[22px] flex-none border-0 rounded-full p-0 bg-ctl text-white grid place-items-center data-selected:bg-accent";

function LaneRow({ r, t }: { r: Row; t: Track }) {
  const { st, act, personColor } = useApp();
  const lane = t.lanes.find((l) => l.id === r.laneId)!;
  const on = st.audition?.track === t.id && st.audition.lane === lane.id;
  return (
    <div className={cx(th, "lane bg-th-lane border-th-lane-line items-center gap-[7px] pr-2 pl-5")} style={{ top: r.y, height: r.h }}>
      <ToggleButton className={auditionBtn} data-audition={`${t.id}/${lane.id}`} isSelected={on} aria-label={`Audition ${lane.name}`}
        onChange={() => act.audition(`${t.id}/${lane.id}`)}>{playIcon(8, 9)}</ToggleButton>
      <span className="dot size-2 rounded-full flex-none" style={{ background: personColor(lane.by) }} />
      <span className="lane-name text-[11px] font-semibold whitespace-nowrap">{lane.name}{lane.by ? ` · ${lane.by}` : ""}</span>
      <span className="lane-src flex-1 text-right text-text3 text-[10px] whitespace-nowrap overflow-hidden text-ellipsis">{lane.src}</span>
    </div>
  );
}

type Grab = { down(e: React.PointerEvent, t: Track): void };

/** Dragging a track header moves the track (as in Logic and Live); the line shows where it lands. */
function useTrackDrag(app: ReturnType<typeof useApp>, rows: Row[], tracks: Track[],
  rowsEl: React.RefObject<HTMLDivElement | null>, setDrop: (d: { id: string; y: number } | null) => void): Grab {
  // A track's block: its header row and its take rows.
  const blocks = tracks.map((t) => {
    const rs = rows.filter((r) => r.kind !== "master" && r.trackId === t.id);
    return { id: t.id, top: rs[0]?.y ?? 0, bottom: rs.length ? rs.at(-1)!.y + rs.at(-1)!.h : 0 };
  }).filter((b) => b.bottom > b.top);
  return {
    down(e, t) {
      if (e.button !== 0 || (isMac && e.ctrlKey)) return; // right button or Ctrl-click: the menu
      if ((e.target as HTMLElement).closest("input, button, [role=slider]")) return;
      const x0 = e.clientX, y0 = e.clientY;
      let moving = false, cancelled = false;
      const slot = (y: number) => {
        const ly = y - (rowsEl.current?.getBoundingClientRect().top ?? 0);
        const i = blocks.findIndex((b) => ly < (b.top + b.bottom) / 2);
        return i < 0 ? blocks.length : i;
      };
      const move = (ev: PointerEvent) => {
        if (!moving && (Math.hypot(ev.clientX - x0, ev.clientY - y0) < 4 || !app.canEdit())) return;
        if (cancelled) return;
        if (!moving) {
          moving = true; app.act.selectTrack(t.id); document.body.style.cursor = "grabbing";
          dragStarted(() => { cancelled = true; document.body.style.cursor = ""; setDrop(null); }); // Esc: the track stays
        }
        const i = slot(ev.clientY);
        setDrop({ id: t.id, y: i < blocks.length ? blocks[i].top : blocks.at(-1)!.bottom });
      };
      const up = (ev: PointerEvent) => {
        removeEventListener("pointermove", move);
        removeEventListener("pointerup", up);
        removeEventListener("pointercancel", up);
        document.body.style.cursor = "";
        setDrop(null);
        if (moving) dragEnded();
        if (moving && !cancelled) app.act.moveTrack(t.id, blocks[slot(ev.clientY)]?.id ?? null);
      };
      addEventListener("pointermove", move);
      addEventListener("pointerup", up);
      addEventListener("pointercancel", up);
    },
  };
}

// The before: box gives the small buttons a few more px to hit, without changing their look (C6).
const tb = "tb relative before:absolute before:-inset-x-[2px] before:-inset-y-[3px] before:content-[''] w-6 flex-none h-[18px] border-0 rounded-[5px] p-0 bg-ctl text-[10px] font-semibold grid place-items-center";

/** The header's bottom edge: drag for this track's height, Option/Alt+drag for every track, double-click to reset (C5). */
function HeightGrip({ id, h }: { id: string; h: number }) {
  const { act } = useApp();
  return (
    <div aria-hidden="true" data-height-grip={id} className="absolute inset-x-0 bottom-0 h-1.5 cursor-ns-resize z-10"
      onDoubleClick={(e) => { e.stopPropagation(); act.trackHeight(e.altKey ? null : id, 64, true); }}
      onPointerDown={(e) => {
        if (e.button !== 0) return;
        e.stopPropagation();
        e.preventDefault();
        const el = e.currentTarget, y0 = e.clientY, all = e.altKey;
        el.setPointerCapture(e.pointerId);
        let last = h;
        dragStarted(() => { act.trackHeight(all ? null : id, h, true); end(); });
        const move = (ev: PointerEvent) => { last = h + ev.clientY - y0; act.trackHeight(all ? null : id, last, false); };
        const end = () => { el.removeEventListener("pointermove", move); el.removeEventListener("pointerup", up); dragEnded(); };
        const up = () => { end(); act.trackHeight(all ? null : id, last, true); };
        el.addEventListener("pointermove", move);
        el.addEventListener("pointerup", up);
      }} />
  );
}

function TrackRow({ r, t, grab, dragging }: { r: Row; t: Track; grab: Grab; dragging: boolean }) {
  const app = useApp();
  const { st, act, canEdit } = app;
  const [renamingHere, setRenaming] = useState(false);
  const renaming = renamingHere || st.renaming === t.id; // also from the header's right-click menu
  const db = st.liveVol.get(t.id) ?? t.volumeDb;
  const pan = st.livePan.get(t.id) ?? t.pan;
  const folded = st.folded.has(t.id);
  return (
    <div className={cx(th, "border-line select-none", t.mute && "muted", dragging && "opacity-50", st.selectedTrack === t.id ? "selected bg-th-selected" : "bg-head hover:bg-[color-mix(in_srgb,var(--color-head),white_3%)]")}
      data-track={t.id} style={{ top: r.y, height: r.h }}
      onClick={(e) => { if (!(e.target as HTMLElement).closest("button, input, [role=slider], [data-height-grip]")) act.selectTrack(t.id); }}
      onPointerDown={(e) => grab.down(e, t)}
      onContextMenu={(e) => { if ((e.target as HTMLElement).closest("input")) return; e.preventDefault(); act.trackMenu(t.id, e.clientX, e.clientY); }}>
      <div className={strip} style={{ background: app.trackColor(t) }} />
      <div className="body flex-1 min-w-0 px-2 py-1.5 flex flex-col justify-between">
        <div className="flex items-center gap-1">
          {t.lanes.length > 0 && (
            <Button className="fold size-4 border-0 p-0 bg-transparent text-text2 grid place-items-center" data-fold={t.id}
              aria-expanded={!folded} aria-label="Show takes" onPress={() => act.fold(t.id)}>
              <svg width="9" height="9" viewBox="0 0 9 9" className={cx("stroke transition-transform duration-150", folded && "-rotate-90")} aria-hidden="true"><path d="M1.5 3l3 3 3-3" /></svg>
            </Button>
          )}
          {renaming
            ? <RenameField name={t.name} onDone={(name) => { setRenaming(false); st.renaming = null; if (name) act.rename(t.id, name); }} />
            : <span className={cx("name text-[12px] font-semibold whitespace-nowrap overflow-hidden text-ellipsis", t.mute && "text-text3")} data-rename={t.id}
              title="Double-click to rename" onDoubleClick={() => { if (canEdit()) setRenaming(true); }}>{t.name}</span>}
          {t.lanes.length > 0 && <span className="chip text-[10px] bg-ctl rounded-lg px-1.5 py-px whitespace-nowrap">{t.lanes.length} take{t.lanes.length === 1 ? "" : "s"}</span>}
          {t.fx.length > 0 && (
            <Button className={cx("chip fx text-[10px] rounded-lg px-1.5 py-px whitespace-nowrap border-0 text-text",
              app.fxTrouble(t) ? "warn bg-[color-mix(in_srgb,var(--color-yellow)_35%,var(--color-ctl))]" : "bg-ctl")}
              data-fxopen={t.id} aria-label="Plug-ins" onPress={() => act.openFx(t.id)}>FX {t.fx.length}</Button>
          )}
          <span className="flex-1" />
          <ToggleButton className={cx(tb, "mute data-selected:bg-yellow data-selected:text-ink")} data-mute={t.id} isSelected={t.mute}
            aria-label={`Mute ${t.name}`} onChange={() => act.mute(t.id)}>M</ToggleButton>
          <ToggleButton className={cx(tb, "solo data-selected:bg-accent data-selected:text-white")} data-solo={t.id} isSelected={st.solo.has(t.id)}
            aria-label={`Solo ${t.name}`} onChange={() => act.solo(t.id)}>S</ToggleButton>
          <ToggleButton className={cx(tb, "arm text-red data-selected:bg-red data-selected:text-white")} data-arm={t.id} isSelected={st.armed === t.id}
            aria-label={`Arm ${t.name} for recording`} isDisabled={!canEdit()} onChange={() => act.arm(t.id)}>
            <svg width="8" height="8" viewBox="0 0 8 8" aria-hidden="true"><circle cx="4" cy="4" r="3.5" /></svg>
          </ToggleButton>
        </div>
        {r.h >= 56 && (
          <div className="flex items-center gap-1">
            <Volume id={t.id} db={db} /><span className={dbLabel}>{fmtDb(db)}</span>
            <Pan id={t.id} pan={pan} /><span className={panLabel}>{fmtPan(pan)}</span>
          </div>
        )}
      </div>
      <HeightGrip id={t.id} h={r.h} />
    </div>
  );
}

export function RenameField({ name, onDone }: { name: string; onDone: (name: string | null) => void }) {
  const [v, setV] = useState(name);
  const done = useRef(false);
  const finish = (save: boolean) => { if (done.current) return; done.current = true; onDone(save && v.trim() ? v.trim().slice(0, 64) : null); };
  return (
    <input autoFocus value={v} aria-label="Track name" onChange={(e) => setV(e.target.value)} onFocus={(e) => e.target.select()}
      className="w-[140px] text-[12px] font-semibold bg-lane border-0 rounded outline-2 outline-solid outline-accent"
      onKeyDown={(e) => { e.stopPropagation(); if (e.key === "Enter") finish(true); if (e.key === "Escape") finish(false); }}
      onBlur={() => finish(true)} />
  );
}
