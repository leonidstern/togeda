// The track headers left of the timeline (headers left: Leo 2026-10-26
// 19:04). Rows come from the canvas scene, so headers and lanes line up; the
// frame loop scrolls #header-rows. The browser panel is ./Browser.tsx.

import { memo, useEffect, useRef, useState } from "react";
import { Button, ToggleButton } from "react-aria-components";
import { useShared, useSignal } from "../../ui/store";
import { cx, lbl, nameBreaks, Select, useTypingFocus } from "../../ui/kit";
import { Icon } from "../../ui/Icon";
import type { Row } from "../canvas";
import { dragEnded, dragStarted } from "../drags";
import { isMac } from "../keys";
import { autoValueAt, returnLetter, type AutoTarget, type Track } from "../model";
import { fmtAuto, parseFxTarget, targetName } from "../automation";
import { useApp } from "./ctx";
import { BypassButton, Loudness, MonoButton } from "./MainChecks";
import { INSERT_LINE, Inserts, insertLines, TailLine } from "./Inserts";
import { RECORDING } from "../features";
import { inputPair, pairName, MIC } from "../inputs";
import { PictureRow } from "./Picture";
import { Activator, BackToArrangement, Meter, PanBox, SoloButton, VolumeBox, type Col } from "./Session";
import { REVIEW, reviewTitle } from "../../review/data";
import { scaleName } from "../midiTools";

export function Headers() {
  const app = useApp();
  // Not again for a clip edit or a collaborator's selection: a clip-heavy room re-rendered every row for each.
  useShared(app.ui, () => app.model.trackStamp());
  useSignal(app.layout); // a track height being dragged
  useSignal(app.rowWindow); // scrolled: other rows come into the page
  const { model, act } = app;
  const rows = app.rows();
  const tracks = model.tracks();
  const byId = new Map(tracks.map((t) => [t.id, t]));
  const last = rows.at(-1);
  // Automation shown on a track's own row (Live's A): its picker sits in the track's header, not a row of its own.
  const onTrack = new Map(rows.filter((r) => r.over).map((r) => [r.trackId, r]));
  const [drop, setDrop] = useState<{ id: string; y: number } | null>(null);
  const rowsEl = useRef<HTMLDivElement>(null);
  // Only the rows near the view are in the page, a screen past each edge (panels-bench: every header re-rendered
  // for each click, 124 ms at 100 tracks); the one with the keyboard's focus, one being renamed or dragged stay.
  const focused = useRef<string | null>(null);
  const [w0, w1] = app.rowWin();
  const keep = (r: Row) => r.kind === "master" || r.kind === "picture" || r.kind === "tempo" || (r.y + r.h >= w0 && r.y <= w1)
    || r.trackId === focused.current || r.trackId === app.st.renaming || r.trackId === drop?.id;
  // The timeline draws the same line across the lanes (canvas.ts trackDrop).
  const grabNow = useTrackDrag(app, rows, tracks, rowsEl, (d) => { setDrop(d); app.st.trackDrop = d?.y ?? null; app.act.invalidate(); });
  // One object for the rows' whole life, so a kept row (TrackRow's sig) still calls this render's drag.
  const grabRef = useRef(grabNow);
  grabRef.current = grabNow;
  const [grab] = useState<Grab>(() => ({ down: (e, t) => grabRef.current.down(e, t) }));
  // Hidden behind the Session View: keep what was drawn, so launches there don't redraw 32 rows (test rerun P1).
  const shown = useRef<React.ReactElement | null>(null);
  if (app.st.view === "session" && shown.current) return shown.current;
  return shown.current = (
    <div id="headers" className="w-[260px] max-[699px]:w-[132px] flex-none flex flex-col border-r border-edge">
      {/* Back to Arrangement gets a line of its own under the buttons, so all of them show in full. */}
      {REVIEW ? <div id="headers-top" className="h-ruler flex-none flex flex-col justify-center px-2.5 bg-fill-2 border-b border-edge leading-[1.3]">
        {/* A reviewer's page: what was sent, by whom; no project tools (Leo 2026-10-28). */}
        <span className="text-sm font-medium">{reviewTitle(REVIEW.data)}</span>
        <span className="text-xs text-fg-2">Sent by {REVIEW.data.by || "the team"}</span>
      </div>
      : <div id="headers-top" className="h-ruler flex-none flex flex-col justify-center gap-1 px-2.5 bg-fill-2 border-b border-edge">
        <div className="flex items-center gap-1">
          {/* Two kinds of track, two buttons (Leo 2026-11-28, "ui for adding midi track vs audio track"). */}
          <Button id="add-track" className={topButton} onPress={() => act.addTrack("audio")}
            data-info="New Audio Track: for recordings and audio files">{lbl("+ Audio")}</Button>
          <Button id="add-midi-track" className={topButton} onPress={() => act.addTrack("midi")}
            data-info="New MIDI Track: for notes, the piano roll and an instrument plug-in">{lbl("+ MIDI")}</Button>
          <ToggleButton id="automation" className={cx(topButton, "max-[699px]:hidden")} isSelected={app.st.autoShow} onChange={act.toggleAuto}
            data-info={app.st.autoShow ? "Automation is drawn on the tracks (A hides it)" : "Show automation on the tracks; no track changes height (A)"}
            >{lbl("Automation")}</ToggleButton>
          {!model.video() && app.canEdit() ? <Button id="add-video" className={cx(topButton, "max-[699px]:hidden")} onPress={() => void app.picture.edit.add()}
            data-info="Add Video…: the picture to work to (.mp4, .mov, .webm, .mkv, or an animated .svg or .html page)">{lbl("+ Video")}</Button>
            : <span id="track-count" className="lbl ml-1 text-fg-3 text-xs whitespace-nowrap">{tracks.length} track{tracks.length === 1 ? "" : "s"}</span>}
        </div>
        {/* Tracks I've hidden (the Tracks list): a line of its own under the buttons, so all of them show in full; a click shows them again. */}
        {app.st.hidden.size > 0 && <Button id="hidden-count" className={cx(topButton, "self-start !text-xs !font-normal")} onPress={() => act.hideTracks([...app.st.hidden], false)}
          data-info="Tracks you've hidden: only you don't see them. Click to show them all, or pick in the Tracks list in the browser panel">{lbl(`${app.st.hidden.size} Hidden · Show All`)}</Button>}
        {app.session.overriding() && <BackToArrangement className="!px-1.5 !text-xs !font-normal" />}
      </div>}
      <div id="header-viewport" className="flex-1 overflow-hidden relative">
        <div id="header-rows" ref={rowsEl} className="absolute inset-x-0 top-0" style={{ height: last ? last.y + last.h : 0 }}
          onFocus={(e) => { focused.current = (e.target as HTMLElement).closest<HTMLElement>("[data-track]")?.dataset.track ?? null; }}
          onBlur={(e) => { if (!rowsEl.current?.contains(e.relatedTarget as Node | null)) focused.current = null; }}>
          {/* Rows are rebuilt on the next frame, so a track deleted since then has none to draw. */}
          {rows.map((r) => r.over || !keep(r) ? null
            : r.kind === "master" ? <MasterRow key="master" r={r} auto={onTrack.get("master")} />
            : r.kind === "picture" ? <PictureRow key="picture" r={r} />
            : r.kind === "tempo" ? <TempoRow key="tempo" r={r} />
            : r.kind === "plan" ? <PlanRow key="plan" r={r} />
            : r.kind === "auto" ? <AutoRow key={r.key} r={r} />
            : !byId.has(r.trackId) ? null
            : REVIEW ? <ReviewMixRow key={r.key} r={r} t={byId.get(r.trackId)!} />
            : r.kind === "lane" ? <LaneRow key={r.key} r={r} t={byId.get(r.trackId)!} />
            : <TrackRow key={r.key} r={r} t={byId.get(r.trackId)!} grab={grab} dragging={drop?.id === r.trackId} auto={onTrack.get(r.trackId)}
              sig={rowSig(app, byId.get(r.trackId)!, r, onTrack.get(r.trackId))} />)}
          {drop && <div id="track-drop" className="absolute inset-x-0 h-px -mt-px bg-accent z-10 pointer-events-none" style={{ top: drop.y }} />}
        </div>
      </div>
    </div>
  );
}

// The buttons above the headers: one height, fill and type, square as in Live, sized so all three show in full (Leo 2026-10-28).
const topButton = "h-ctl-sm flex-none px-1.5 inline-flex items-center rounded-2 border-0 bg-fill-3 text-fg text-xs whitespace-nowrap "
  + "hover:bg-fill-4 data-selected:bg-accent data-selected:text-white";

const th = "th absolute inset-x-0 flex border-b overflow-hidden";
// Main's rows follow it to the bottom of the view when the tracks don't fit (main.tsx pinOf sets --pin), over the tracks.
const pinned = { transform: "translateY(var(--pin, 0px))", zIndex: 1, boxShadow: "0 -1px 0 var(--pin-line, transparent)" };
const strip = "strip w-1 my-1.5 ml-1 rounded-1 flex-none";

function MasterRow({ r, auto }: { r: Row; auto?: Row }) {
  const { model, st, act } = useApp();
  const db = st.liveVol.get("master") ?? model.master().volumeDb;
  const t = model.masterTrack();
  // Laid out as a track's header (Leo 2026-10-28): Mono and Bypass where a track has its number and S, the volume under
  // them; on the left the name with the loudness, then Main's inserts one per line.
  return (
    <div className={cx(th, "master border-edge select-none", st.selectedTrack === "master" ? "selected bg-fill-2-solid" : "bg-fill-1-solid")} style={{ top: r.y, height: r.h, ...pinned }}
      data-track="master" onClick={(e) => { if (!(e.target as HTMLElement).closest("button, input, [role=slider], [data-insert]")) act.selectTrack("master"); }}>
      <div className={strip} style={{ background: "var(--color-fg)" }} />
      <div className="body flex-1 min-w-0 pl-2 pr-1 pt-1 pb-0.5 flex flex-col gap-0.5 overflow-hidden">
        <div className="h-ctl-xs flex-none flex items-center min-w-0">
          <span className="name text-sm font-medium whitespace-nowrap">Main</span>
        </div>
        {/* Its own line, so the numbers show in full next to Mono and Bypass (Leo 2026-10-28). */}
        <Loudness short className="-mt-0.5 self-start whitespace-nowrap" />
        {auto && <AutoControls r={auto} />}
        {t && <Inserts t={t} sel="master" lines={insertLines(r.h - 13 - (auto ? INSERT_LINE : 0))} />}
      </div>
      <div className="ctl flex-none grid grid-cols-[40px_40px] auto-rows-[18px] gap-x-1 gap-y-0.5 pt-1 pr-1.5 content-start max-[699px]:hidden">
        <MonoButton className="!px-0" />
        <BypassButton className="!px-0" />
        <VolumeBox id="master" db={db} name="Main" at="h" className="!h-ctl-xs !w-10" />
      </div>
      <Meter id="master" className="w-[5px] my-1.5 mr-1.5 flex-none" />
      <HeightGrip id="master" h={r.h} />
    </div>
  );
}

/**
 * The tempo track's header: its name with the tempo and signature at my
 * playhead, and how to add changes, as Logic's global tracks show them.
 */
function TempoRow({ r }: { r: Row }) {
  const app = useApp();
  const { model, act, here, playhead, canEdit } = app;
  useSignal(here);
  const t = playhead(), [n, d] = model.sigAt(t), bpm = model.bpmAt(t);
  const menu = (e: { clientX: number; clientY: number }) => act.openMenu(e.clientX, e.clientY, app.tempo.menu(t, -1, -1));
  return (
    <div className={cx(th, "tempo border-main bg-fill-1-solid select-none")} style={{ top: r.y, height: r.h }} data-track="tempo"
      onContextMenu={(e) => { e.preventDefault(); menu(e); }}>
      <div className={strip} style={{ background: "var(--color-accent)" }} />
      <div className="body flex-1 min-w-0 pl-2 pr-2 pt-1 pb-1 flex flex-col gap-0.5">
        <div className="h-ctl-xs flex-none flex items-center gap-2 min-w-0">
          <span className="name text-sm font-medium whitespace-nowrap">Tempo</span>
          <span className="text-xs text-fg-2 whitespace-nowrap tabular-nums" data-tempo-here>{Number(bpm.toFixed(2))} BPM · {n}/{d}</span>
        </div>
        <span className="text-xs text-fg-3 leading-[1.3]">{canEdit() ? "Double-click the line to add a tempo change, the top strip a time signature" : "Tempo and time signature changes"}</span>
      </div>
    </div>
  );
}

/**
 * The Plan row's header (../planEdit.ts): Claude's color and Plan, and the key when the project has one. No pickers
 * (Leo 2026-11-30, "go b" on the simpler row): Tension only, snapping from the sections.
 */
function PlanRow({ r }: { r: Row }) {
  const app = useApp();
  const { model, act } = app;
  useShared(app.ui, () => JSON.stringify(model.scale()));
  const sc = model.scale();
  const menu = (e: { clientX: number; clientY: number }) => act.openMenu(e.clientX, e.clientY, app.plan.menu(app.playhead(), -1, -1));
  return (
    <div className={cx(th, "plan border-edge bg-fill-1-solid select-none")} style={{ top: r.y, height: r.h }} data-track="plan"
      onContextMenu={(e) => { e.preventDefault(); menu(e); }}>
      <div className={strip} style={{ background: app.personColor("Claude") }} />
      <div className="body flex-1 min-w-0 pl-2 pr-2 pt-1 pb-1 flex flex-col gap-1">
        <div className="h-ctl-xs flex-none flex items-center gap-2 min-w-0">
          <span className="name text-sm font-medium whitespace-nowrap">Plan</span>
          {sc && <span className="text-xs text-fg-2 whitespace-nowrap" data-plan-key>{scaleName(sc)}</span>}
        </div>
      </div>
    </div>
  );
}

const MODES = [
  { id: "off", label: "Off" }, { id: "read", label: "Read" }, { id: "touch", label: "Touch" }, { id: "latch", label: "Latch" },
];

/**
 * An automation lane's header (AUT-51): what it automates, the track's mode
 * (Off and Read for everyone; Touch and Latch record my moves while playing,
 * as in Pro Tools) and the value at my playhead.
 */
function AutoRow({ r }: { r: Row }) {
  const { model, act } = useApp();
  const track = r.trackId, target = r.laneId as AutoTarget;
  if (track !== "master" && !model.track(track)) return null; // deleted since the rows were built
  return (
    <div className={cx(th, "auto bg-fill-1-solid border-sunk items-center gap-1.5 pr-2 pl-5")} style={{ top: r.y, height: r.h, ...(track === "master" && pinned) }}
      data-auto={`${track}/${target}`}
      onContextMenu={(e) => { e.preventDefault(); act.autoMenu(track, target, e.clientX, e.clientY); }}>
      <div className={strip} style={{ background: r.color, opacity: 0.5 }} />
      <AutoControls r={r} />
      <AutoValue track={track} target={target} />
    </div>
  );
}

/** A lane's two pickers: what it automates and the track's mode. On the track's own row they sit in its header. */
function AutoControls({ r }: { r: Row }) {
  const app = useApp();
  const { model, st, act, canEdit } = app;
  const target = r.laneId as AutoTarget, track = r.trackId, node = app.autoNode(track);
  const lane = node ? model.autoLane(node, target) : undefined;
  if (track !== "master" && !model.track(track)) return null; // deleted since the rows were built
  const mode = lane?.read === false ? "off" : st.autoMode.get(track) ?? "read";
  // Volume and Pan, then the plug-in lanes the track shows or has points in (Show Plug-in Lane in the lane's menu adds one).
  const own = track === "master" ? [{ id: "vol", label: r.over ? "Volume" : "Main Volume" }] : model.track(track)?.vca ? [{ id: "vol", label: "Volume" }]
    : [{ id: "vol", label: "Volume" }, { id: "pan", label: "Pan" }];
  const fx = model.track(track)?.vca ? [] : [...new Set([...app.autoShownOf(track), ...[...model.autoLanes().values()].filter((l) => l.node === node && l.pts.length).map((l) => l.target)])]
    .filter((t) => parseFxTarget(t) && (track === "master" ? model.masterTrack() : model.track(track))?.fx.some((f) => f.key === parseFxTarget(t)!.slot));
  // A plug-in lane by its parameter's name (the header is narrow); the plug-in's too when two share a name.
  const fxSlot = (t: string) => (track === "master" ? model.masterTrack() : model.track(track))?.fx.find((f) => f.key === parseFxTarget(t)?.slot);
  const short = (t: string) => { const full = targetName(t, node), plug = fxSlot(t)?.name; return plug && full.startsWith(`${plug} `) ? full.slice(plug.length + 1) : full; };
  const names = fx.map(short);
  const targets = [...own, ...fx.map((t, i) => ({ id: t, label: names.indexOf(names[i]) !== names.lastIndexOf(names[i]) ? targetName(t, node) : names[i] }))];
  return (
    <div className={cx("flex items-center flex-none", r.over ? "gap-px h-[18px]" : "gap-1.5")} data-auto={r.over ? `${track}/${target}` : undefined} data-auto-on-track={r.over ? track : undefined}
      onContextMenu={r.over ? (e) => { e.preventDefault(); e.stopPropagation(); act.autoMenu(track, target, e.clientX, e.clientY); } : undefined}>
      <Select small label={`Automation lane of ${track === "master" ? "Main" : model.track(track)?.name ?? ""}`} value={target}
        className={cx(r.over ? "w-[72px]" : "w-[78px]", "flex-none")} data-auto-target={`${track}/${target}`} options={targets}
        onChange={(v) => act.autoTarget(track, target, v as AutoTarget)}
        data-info={r.over ? `Automation drawn on this track${parseFxTarget(target) ? ` (${targetName(target, node)})` : ""}: pick Volume, Pan or a plug-in's lane · right-click the line for another lane under the track or a plug-in parameter (A hides automation)` : undefined} />
      <Select small label="Automation mode" value={mode} className={cx("w-[66px] flex-none", (mode === "touch" || mode === "latch") && "[&_.lbl]:text-danger")}
        data-auto-mode={track} isDisabled={!canEdit()} options={MODES} onChange={(v) => act.autoMode(track, v as never)}
        data-info="Off: the lanes don't play, for everyone · Read: they play · Touch and Latch: your moves while playing are recorded (only you are in Touch or Latch)" />
    </div>
  );
}

/** The lane's value at my playhead, five times a second while it plays. */
function AutoValue({ track, target }: { track: string; target: AutoTarget }) {
  const app = useApp();
  const el = useRef<HTMLSpanElement>(null);
  useEffect(() => {
    const show = () => {
      const node = app.autoNode(track), lane = node ? app.model.autoPlays(node, target) : undefined;
      if (el.current) el.current.textContent = lane ? fmtAuto(target, autoValueAt(lane.pts, target, app.playhead())) : "";
    };
    show();
    const id = setInterval(show, 200);
    return () => clearInterval(id);
  }, [app, track, target]);
  return <span ref={el} data-auto-value={`${track}/${target}`} className="flex-1 text-right text-micro text-fg-2 tabular-nums whitespace-nowrap"
    data-info={`${targetName(target, app.autoNode(track))} at the playhead`} />;
}

export const auditionBtn = "audition size-ctl-sm flex-none border-0 rounded-2 p-0 bg-fill-3 text-white grid place-items-center data-selected:bg-accent";

function LaneRow({ r, t }: { r: Row; t: Track }) {
  const { st, act, personColor, canEdit } = useApp();
  const lane = t.lanes.find((l) => l.id === r.laneId);
  if (!lane) return null; // deleted since the rows were built
  const on = st.audition?.track === t.id && st.audition.lane === lane.id;
  return (
    <div className={cx(th, "lane bg-fill-1-solid border-sunk items-center gap-2 pr-2 pl-5")} style={{ top: r.y, height: r.h }}>
      <ToggleButton className={auditionBtn} data-audition={`${t.id}/${lane.id}`} isSelected={on} aria-label={`Audition ${lane.name}`}
        onChange={() => act.audition(`${t.id}/${lane.id}`)}><Icon name="playSm" /></ToggleButton>
      <span className="dot size-2 rounded-full flex-none" style={{ background: personColor(lane.by) }} />
      <span className="lane-name text-xs font-medium whitespace-nowrap">{lane.name}{lane.by ? ` · ${lane.by}` : ""}</span>
      <span className="flex-1" />
      {/* Pro Tools' up arrow on a playlist lane: the range selected on this take (or all of it) goes into what the track plays. */}
      {canEdit() && <Button className={topButton} data-copy-main={`${t.id}/${lane.id}`} onPress={() => act.copyToMain(t.id, lane.id)}>{lbl("Copy to Main")}</Button>}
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
    return { id: t.id, top: rs[0]?.y ?? 0, bottom: Math.max(0, ...rs.map((r) => r.y + r.h)) }; // its automation on the track ends where it does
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
const tb = "tb relative before:absolute before:-inset-x-[2px] before:-inset-y-[3px] before:content-[''] w-6 flex-none h-ctl-xs border-0 rounded-1 p-0 bg-fill-3-solid text-micro font-medium grid place-items-center";

/** The header's bottom edge: drag for this track's height, Option/Alt+drag for every track, double-click to reset (C5). */
export function HeightGrip({ id, h, reset = 64 }: { id: string; h: number; reset?: number }) {
  const { act } = useApp();
  return (
    <div aria-hidden="true" data-height-grip={id} className="absolute inset-x-0 bottom-0 h-1.5 cursor-ns-resize z-10"
      onDoubleClick={(e) => { e.stopPropagation(); act.trackHeight(e.altKey ? null : id, reset, true); }}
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

/** A reviewer's one track: the printed mix, with no controls (Leo 2026-10-28, "Review mode, with defaults"). */
function ReviewMixRow({ r, t }: { r: Row; t: Track }) {
  const app = useApp();
  const sent = REVIEW!.data;
  return (
    <div className={cx(th, "border-edge select-none bg-fill-2-solid")} data-track={t.id} style={{ top: r.y, height: r.h }}>
      <div className={strip} style={{ background: app.trackColor(t) }} />
      <div className="body flex-1 min-w-0 pl-2 pr-2 pt-1 flex flex-col gap-0.5">
        <span className="name text-sm font-medium whitespace-nowrap">{t.name}</span>
        <span className="text-xs text-fg-2">The mix as you hear it</span>
        {sent.people.length > 1 && <span className="text-xs text-fg-3 whitespace-normal">Reviewers: {sent.people.map((p) => p.name).join(", ")}</span>}
      </div>
    </div>
  );
}

/**
 * What a track's header shows, as one string: the row redraws only when it changes, so a click on one header
 * doesn't redraw every other (panels-bench, 100 tracks). The doc's part is trackStamp (anything but clips,
 * markers and Project Audio); the rest is this person's state the row and its parts (Inserts, the compact
 * controls, AutoControls) read. A row reading something new adds it here.
 */
function rowSig(app: ReturnType<typeof useApp>, t: Track, r: Row, auto?: Row): string {
  const { st, model, bridge } = app, id = t.id;
  const ins = st.insertEdit?.track === id ? JSON.stringify(st.insertEdit) : "";
  const fx = st.selectedTrack === id ? st.fxSel.join() : "";
  return [model.trackStamp(), r.key, r.y, r.h, auto ? `${auto.key}:${auto.laneId}:${auto.h}` : "", t.lanes.length,
    app.selectedTracks().includes(id), st.selectedTrack === id, fx, ins, st.liveVol.get(id) ?? "", st.livePan.get(id) ?? "",
    st.takesShown.has(id), st.renaming === id, st.closedGroups.has(id), st.solo.has(id), st.armed === id,
    st.autoMode.get(id) ?? "", app.canEdit(), bridgeSig(bridge, id), app.trackColor(t), heldBy(st, id)].join("|");
}
/** The agent still building this track (muted for now) or a plug-in it added here (bypassed for now): ../agentHold.ts. */
function heldBy(st: ReturnType<typeof useApp>["st"], id: string): string {
  const t = st.held.tracks.get(id);
  if (t) return `t:${t}`;
  for (const [k, by] of st.held.slots) if (k.startsWith(`${id}|`)) return `s:${by}`;
  return "";
}
/** The plug-in host's part of a header: its state, this track's chain and the plug-ins it knows. */
function bridgeSig(bridge: ReturnType<typeof useApp>["bridge"], id: string): string {
  const c = bridge.chains.get(id);
  return `${bridge.state}|${bridge.plugins.length}|${c ? `${c.stream}:${c.latency}:${c.slots.map((x) => `${x.key}=${x.status}:${x.plugin ?? ""}`).join(",")}` : ""}`;
}

const TrackRow = memo(function TrackRow({ r, t, grab, dragging, auto }: { r: Row; t: Track; grab: Grab; dragging: boolean; auto?: Row; sig: string }) {
  const app = useApp();
  const { st, act, canEdit } = app;
  const [renamingHere, setRenaming] = useState(false);
  const [over, setOver] = useState(false); // something from the browser or the desktop is over it
  const renaming = renamingHere || st.renaming === t.id; // also from the header's right-click menu
  const db = st.liveVol.get(t.id) ?? t.volumeDb;
  const pan = st.livePan.get(t.id) ?? t.pan;
  const folded = !st.takesShown.has(t.id);
  // A long name wraps to two lines (Leo 2026-10-28) and takes room from the inserts under it.
  const nameRef = useRef<HTMLDivElement>(null);
  const [nameH, setNameH] = useState(18);
  useEffect(() => {
    const el = nameRef.current;
    if (!el) return;
    const ro = new ResizeObserver(() => setNameH(Math.max(18, Math.round(el.offsetHeight))));
    ro.observe(el);
    return () => ro.disconnect();
  }, []);
  // The column shape the compact controls take (Session.tsx): its number, or its letter for a return.
  const ti = app.model.tracks().findIndex((x) => x.id === t.id), ri = app.model.returns().findIndex((x) => x.id === t.id);
  const col: Col = { id: t.id, kind: ri >= 0 ? "return" : "audio", name: t.name, color: app.trackColor(t), label: ri >= 0 ? returnLetter(ri) : String(ti + 1), t };
  // Audio To and Audio From, when they aren't the master and the microphone.
  const route = app.model.routes().get(t.id);
  // A member playing into its own group needs no line: the indent shows it.
  const toName = route?.to && route.to !== t.parent ? app.model.allTracks().find((x) => x.id === route.to)?.name : null;
  const groupOpen = !!t.group && !st.closedGroups.has(t.id);
  const memberCount = t.group ? app.model.members(t.id).length : t.vca ? app.model.vcaMembers(t.id).length : 0;
  const mix = app.model.mixGroup(t.mix);
  const vca = t.vcaOf ? app.model.track(t.vcaOf) : undefined;
  const ancestors: Track[] = [];
  for (let p = t.parent, k = 0; p && k < 16; p = ancestors[0]?.parent, k++) { const g = app.model.track(p); if (!g) break; ancestors.unshift(g); }
  const pair = inputPair(t.input);
  const fromName = pair !== null ? pairName(pair) : t.input === MIC ? "Mic" : t.input ? app.model.allTracks().find((x) => x.id === t.input && x.id !== t.id)?.name : null;
  // After the inserts, where the sound goes next: Audio To when it isn't Main, a feedback loop, Audio From.
  const tail = [
    ...(toName ? [<TailLine key="to" data-to-tag={t.id} data-info={`Plays into ${toName}`}>→ {toName}</TailLine>] : []),
    ...(route?.problem === "loop" ? [<TailLine key="loop" data-to-tag={t.id} className="loop !text-danger"
      data-info="Its Output would make a feedback loop, so this track plays to the Main track.">Loop: plays to Main</TailLine>] : []),
    ...(mix ? [<TailLine key="mix" data-mix-tag={t.id} className={cx(!mix.on && "!text-fg-3")}
      data-info={mix.on ? `In mix group ${mix.name}: its volume, mute, solo and selection move with the group's other tracks.` : `In mix group ${mix.name}, which is off: the track moves on its own.`}>
      Mix group: {mix.name}{mix.on ? "" : " (off)"}</TailLine>] : []),
    ...(vca?.vca ? [<TailLine key="vca" data-vca-tag={t.id} data-info={`Follows ${vca.name}: its fader, mute and solo move this track too.`}>VCA: {vca.name}</TailLine>] : []),
    ...(RECORDING && fromName ? [<TailLine key="from" data-from-tag={t.id} data-info={`Records from ${fromName}`}>← {fromName}</TailLine>] : []),
    // Protect Track: shown to everyone, with who did it.
    ...(t.protect ? [<TailLine key="protect" data-protect-tag={t.id} className="inline-flex items-center gap-1"
      data-info={`Protected by ${t.protect.name}: nothing on this track can change until someone unprotects it (right-click the header).`}>
      <Icon name="lock" />Protected by {t.protect.name}</TailLine>] : []),
  ];
  return (
    <div className={cx(th, "border-edge select-none", t.mute && "muted", t.off && "inactive", dragging && "opacity-50", app.selectedTracks().includes(t.id) ? "selected bg-fill-2-solid" : "bg-fill-2-solid hover:bg-[color-mix(in_srgb,var(--color-fill-2),white_3%)]",
      over && "shadow-[inset_0_0_0_1px_var(--color-accent)]")}
      data-track={t.id} style={{ top: r.y, height: r.h }}
      onClick={(e) => { if (!(e.target as HTMLElement).closest("button, input, [role=slider], [data-height-grip], [data-insert]")) act.selectTrack(t.id, e.metaKey || e.ctrlKey ? "toggle" : e.shiftKey ? "extend" : undefined); }}
      onPointerDown={(e) => { if (!(e.target as HTMLElement).closest("[data-insert]")) grab.down(e, t); }}
      onContextMenu={(e) => { if ((e.target as HTMLElement).closest("input")) return; e.preventDefault(); act.trackMenu(t.id, e.clientX, e.clientY); }}
      onDragOver={(e) => { if (canEdit() && e.dataTransfer.types.some((x) => x === "Files" || x.startsWith("application/x-daw-"))) { e.preventDefault(); setOver(true); } }}
      onDragLeave={() => setOver(false)}
      onDrop={(e) => { setOver(false); if (app.browse.drop(e.dataTransfer, t.group ? null : t.id, null)) e.preventDefault(); }}>
      {/* Members sit indented under their group, a line in each group's color down their left (Logic's stacks). */}
      {ancestors.map((g) => <div key={g.id} className="w-3 flex-none relative" data-in-group={g.id}>
        <div className="absolute left-1 inset-y-0 w-px" style={{ background: app.trackColor(g) }} /></div>)}
      <div className={strip} style={{ background: app.trackColor(t) }} />
      {/* Left: the name line, then the inserts one per line (Leo 2026-10-28, Pro Tools' Edit window inserts). */}
      <div className="body flex-1 min-w-0 pl-2 pr-1 pt-1 pb-0.5 flex flex-col gap-0.5 overflow-hidden">
        {/* The tags (takes, Time) wrap under the name rather than squeeze it mid-word; Record Enable stays at the line's end. */}
        <div ref={nameRef} className="min-h-[18px] flex-none flex items-start gap-x-1 min-w-0">
          <div className="flex-1 min-w-0 flex flex-wrap items-center gap-x-1 gap-y-0.5">
            {t.group && (
              <Button className="fold size-4 border-0 p-0 bg-transparent text-fg-2 grid place-items-center" data-group-fold={t.id}
                aria-expanded={groupOpen} aria-label={groupOpen ? "Close group" : "Open group"} onPress={() => act.foldGroup(t.id)}>
                <Icon name="chevron" className={cx("transition-transform duration-150", !groupOpen && "-rotate-90")} />
              </Button>
            )}
            {t.lanes.length > 0 && (
              <Button className="fold size-4 border-0 p-0 bg-transparent text-fg-2 grid place-items-center" data-fold={t.id}
                aria-expanded={!folded} aria-label={folded ? "Show takes" : "Hide takes"} onPress={() => act.fold(t.id)}>
                <Icon name="chevron" className={cx("transition-transform duration-150", folded && "-rotate-90")} />
              </Button>
            )}
            {renaming
              ? <RenameField name={t.name} onDone={(name, dir) => {
                setRenaming(false); st.renaming = null;
                if (name) act.rename(t.id, name);
                // Tab, Shift+Tab, Cmd+↓ and Cmd+↑: on to the next or previous track's name (Pro Tools).
                if (dir) {
                  const ids = app.rows().filter((x) => x.kind === "track").map((x) => x.trackId), next = ids[ids.indexOf(t.id) + dir];
                  if (next) { st.renaming = next; st.selectedTrack = next; }
                }
                app.ui.bump();
              }} />
              : <span className={cx("name text-sm leading-[14px] font-medium shrink-0 max-w-full line-clamp-2 [overflow-wrap:anywhere]", (t.mute || t.off) && "text-fg-3")} data-rename={t.id}
                data-info="Double-click to rename" onDoubleClick={() => { if (canEdit()) setRenaming(true); }}>{nameBreaks(t.name)}</span>}
            {t.lanes.length > 0 && <span className="chip text-micro bg-fill-3 rounded-1 px-1.5 py-px whitespace-nowrap">{t.lanes.length} take{t.lanes.length === 1 ? "" : "s"}</span>}
            {(t.group || t.vca) && <span className="chip text-micro bg-fill-3 rounded-1 px-1.5 py-px whitespace-nowrap" data-group-count={t.id}>{t.vca ? "VCA · " : ""}{memberCount} track{memberCount === 1 ? "" : "s"}</span>}
            {/* Pro Tools' timebase (Leo 2026-10-28): a Time track keeps its clips at their time when the tempo changes. */}
            {/* Pro Tools' Make Inactive: the header greys out; the chip says why it's silent. */}
            {t.off && <span className="chip text-micro bg-fill-3 rounded-1 px-1.5 py-px whitespace-nowrap text-fg-2" data-inactive={t.id}
              data-info="Inactive: plays nothing and its plug-ins don't run, for everyone · right-click the header: Make Active">Inactive</span>}
            {/* Something an agent added and is still building (Leo 2026-11-30): quiet for you until it's done. */}
            {(() => {
              const h = heldBy(st, t.id);
              if (!h) return null;
              const who = h.slice(2), track = h.startsWith("t:");
              return <span className="chip text-micro bg-fill-3 rounded-1 px-1.5 py-px text-fg-2" data-held={t.id}
                data-info={track ? `New from ${who}: muted for you while ${who} works on it, back on when it's done` : `A plug-in ${who} added: off for you while ${who} works on it, on when it's done`}>
                {track ? `Muted while ${who} works` : `New plug-in off while ${who} works`}</span>;
            })()}
            {/* MIDI and audio tracks hold different clips (Leo 2026-11-28): the chip says which this is. */}
            {t.midi && <span className="chip text-micro bg-fill-3 rounded-1 px-1.5 py-px whitespace-nowrap" data-midi-track={t.id}
              data-info="MIDI track: holds MIDI clips (notes) and plays them through its instrument · audio goes on audio tracks">MIDI</span>}
            {t.timebase === "time" && <span className="timebase chip text-micro bg-fill-3 rounded-1 px-1.5 py-px whitespace-nowrap" data-timebase={t.id}
              data-info="Time track: clips and automation stay at their time when the tempo changes · right-click the header to change the timebase">Time</span>}
          </div>
          {/* MIDI tracks too (pick 1): an armed MIDI track records and plays what a controller plays. */}
          {RECORDING && <ToggleButton className={cx(tb, "arm text-danger data-selected:bg-danger data-selected:text-white !rounded-1")} data-arm={t.id} isSelected={st.armed === t.id}
            aria-label={`Arm ${t.name} for recording`} isDisabled={!canEdit()} onChange={() => act.arm(t.id)}>
            <Icon name="arm" />
          </ToggleButton>}
        </div>
        {/* Automation on the track (A): what it shows and the mode, on the line under the name; the inserts move down one. */}
        {auto && <AutoControls r={auto} />}
        <div className={cx("contents", t.off && "[&>*]:opacity-40")}><Inserts t={t} sel={t.id} lines={insertLines(r.h - (nameH - 18) - (auto ? INSERT_LINE : 0))} tail={tail} /></div>
      </div>
      {/* Right: Live's compact controls in one block, as in the Session mixer: the number turns the track on and off (mute), S solos; volume and pan under them. */}
      <div className={cx("ctl flex-none grid grid-cols-[40px_40px] auto-rows-[18px] gap-x-1 gap-y-0.5 pt-1 pr-1.5 content-start max-[699px]:hidden", t.off && "opacity-40")}>
        <Activator c={col} className="!h-ctl-xs text-xs" />
        <SoloButton c={col} className="!h-ctl-xs" />
        {r.h >= 48 && <>
          <VolumeBox id={t.id} db={db} name={t.name} at="h" className="!h-ctl-xs !w-10" />
          {t.vca ? <span /> : <PanBox id={t.id} pan={pan} name={t.name} at="h" className="!h-ctl-xs !w-10" />}
        </>}
      </div>
      <Meter id={t.id} className="w-[5px] my-1.5 mr-1.5 flex-none" />
      <HeightGrip id={t.id} h={r.h} />
    </div>
  );
}, (a, b) => a.sig === b.sig && a.dragging === b.dragging);

/** A track's name field: Enter saves, Esc doesn't; Tab or Cmd+↓ saves and opens the next track's name, Shift+Tab or Cmd+↑ the previous one's. */
export function RenameField({ name, onDone }: { name: string; onDone: (name: string | null, dir?: 1 | -1) => void }) {
  const [v, setV] = useState(name);
  const done = useRef(false);
  const finish = (save: boolean, dir?: 1 | -1) => { if (done.current) return; done.current = true; onDone(save && v.trim() ? v.trim().slice(0, 64) : null, dir); };
  const { ref, early } = useTypingFocus<HTMLInputElement>();
  return (
    <input ref={ref} value={v} aria-label="Track name" onChange={(e) => setV(e.target.value)} onFocus={(e) => e.target.select()}
      className="w-[140px] text-sm font-medium bg-page border-0 rounded-1 outline-none shadow-[inset_0_0_0_1px_rgba(255,255,255,0.3)]"
      onKeyDown={(e) => {
        e.stopPropagation();
        if (e.key === "Enter") finish(true);
        else if (e.key === "Escape") finish(false);
        else if (e.key === "Tab" || ((e.metaKey || e.ctrlKey) && (e.key === "ArrowDown" || e.key === "ArrowUp"))) {
          e.preventDefault();
          finish(true, e.key === "ArrowUp" || (e.key === "Tab" && e.shiftKey) ? -1 : 1);
        }
      }}
      onBlur={() => { if (!early()) finish(true); }} />
  );
}
