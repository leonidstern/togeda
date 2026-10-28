// Top bar (PUX-20): sidebar, title and sync status, transport, loop, the
// position/tempo/signature display, snap, people, panel toggles, Share,
// Export and Import. The position text and the playing state are written
// by the frame loop in main.ts (#position, #play.on), not by React.

import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { Button, ToggleButton } from "react-aria-components";
import { useSignal } from "../../ui/store";
import { Avatar, cx, Push, Seg, Select, Tip, Tool, ToolToggle } from "../../ui/kit";
import { Icon } from "../../ui/Icon";
import { PEOPLE } from "../../palette";
import { keyLabel, keyOf } from "../keys";
import { commentKey } from "../keySet";
import { useApp } from "./ctx";
import { ScrubField } from "./ScrubField";
import { PPQ } from "../model";
import { fmtBars, parseBars } from "../values";
import { AudioMenu } from "./Audio";
import { RECORDING } from "../features";
import { LaunchQuantize } from "./Session";
import { ToolbarTimecode } from "./Picture";
import { REVIEW, reviewTitle } from "../../review/data";
import type { Collab } from "../collab";

const SNAP = [["bar", "Bar"], ["2", "1/2"], ["2t", "1/2T"], ["4", "1/4"], ["4t", "1/4T"], ["8", "1/8"], ["8t", "1/8T"], ["16", "1/16"], ["16t", "1/16T"],
  ["32", "1/32"], ["32t", "1/32T"], ["off", "Off"]].map(([id, label]) => ({ id, label }));
// What the arrows move clips by (Pro Tools' Nudge): the grid, a note, or a time.
const NUDGE = [["grid", "Grid"], ["16", "1/16"], ["32", "1/32"], ["64", "1/64"], ["1ms", "1 ms"], ["10ms", "10 ms"], ["100ms", "100 ms"]].map(([id, label]) => ({ id, label }));
// What goes, in order, while the toolbar doesn't fit: the Snap caption, the
// Audio caption, all avatars but one, Toolbar's `tools` (Import and Export
// first, into More), the review's sending progress (the Share window has it
// too), the loop fields, then a narrower position and title.
const SNAP_AT = 1, AUDIO_AT = 2, AVATARS_AT = 3, CHIP_AT = 10, LOOP_AT = 11, FOLDS = 12;
const segBtn = "w-9 h-seg border-0 rounded-1 text-text flex items-center justify-center";

export function Toolbar() {
  const app = useApp();
  useSignal(app.ui);
  const { sync, st, rec, act } = app;
  const collab = app.collab();
  const file = useRef<HTMLInputElement>(null);
  const [naming, setNaming] = useState<string | null>(null);
  const cancel = useRef(false);
  const renamable = !!collab?.info && (collab.info.role === "owner" || collab.info.role === "editor") && !collab.preview;
  // One avatar per person, however many tabs they have open (I4).
  const people = ([[sync.me, { user: sync.user, colorIdx: sync.colorIdx() }], ...app.others()] as [string, { user: string; colorIdx: number }][])
    .filter(([, p], i, all) => all.findIndex(([, q]) => q.user === p.user) === i);
  // A narrow window (half a 14-inch screen) can't fit the whole bar (U1, U2):
  // first the avatars stack to one, then the buttons on the right go, the
  // last first, into a More menu. Rechecked whenever the bar's width or what
  // is on it changes.
  const bar = useRef<HTMLElement>(null);
  const [fold, setFold] = useState({ n: 0, at: "" });
  const phone = usePhone();
  const what = `${people.length}|${st.view}|${collab ? collab.preview : "-"}|${collab ? chipText(collab) : ""}|${phone}`;
  const n = fold.at === what ? fold.n : 0;
  useLayoutEffect(() => {
    const el = bar.current;
    if (fold.at !== what) { setFold({ n: 0, at: what }); return; }
    if (el && el.scrollWidth > el.clientWidth + 1 && n < FOLDS) setFold({ n: n + 1, at: what });
  });
  useLayoutEffect(() => {
    const el = bar.current;
    if (!el) return;
    let w = el.clientWidth;
    const ro = new ResizeObserver(() => { if (el.clientWidth !== w) { w = el.clientWidth; setFold((f) => ({ ...f, n: 0 })); } });
    ro.observe(el);
    return () => ro.disconnect();
  }, []);
  const shown = n >= AVATARS_AT ? 1 : 5;
  const unread = collab && !collab.preview ? collab.unreadCount() : 0;
  // What folds, in order (the last on the bar first). Each is also a More menu entry.
  const all = [
    { id: "import", label: "Import…", run: () => file.current?.click(), gesture: true },
    { id: "export", label: "Export…", keys: keyOf(app.commands, "export"), run: act.exportDialog },
    ...(collab ? [{ id: "history", label: "Version History", keys: keyLabel("Alt+H"), checked: collab.panel === "history", run: () => collab.togglePanel("history") }] : []),
    ...(collab && !collab.preview ? [{ id: "comments", label: unread ? `Comments (${unread} New)` : "Comments", keys: keyLabel(commentKey(app.keySet())), checked: collab.panel === "comments", run: () => collab.togglePanel("comments") }] : []),
    { id: "midi", label: "MIDI Map Mode", keys: keyLabel("Alt+M"), checked: app.midi.mapping, run: () => act.midiMap() },
    { id: "fx", label: "Track View", keys: keyOf(app.commands, "detail"), checked: st.fx, run: act.toggleFx },
  ];
  // A phone keeps Comments on the bar the longest (a reviewer's main button), has no MIDI Map or Track View, and Share goes into More.
  const tools = phone ? [...all.filter((t) => !["comments", "midi", "fx"].includes(t.id)), ...all.filter((t) => t.id === "comments")] : all;
  const folded = new Set(tools.slice(0, Math.max(0, n - AVATARS_AT - (n >= CHIP_AT ? 1 : 0))).map((t) => t.id));
  const more = [...tools.filter((t) => folded.has(t.id)).reverse(),
    ...(phone && collab && !collab.preview ? [{ id: "share", label: "Share…", run: () => collab.openShare() }] : [])];
  if (REVIEW) return <ReviewBar collab={collab} />;
  return (
    <header ref={bar} id="toolbar" className="h-toolbar flex-none flex items-center gap-1.5 min-[1360px]:gap-2 px-2 min-[1360px]:px-3 bg-panel border-b border-line shadow-[inset_0_-1px_0_rgba(255,255,255,0.04)]">
      <Tool dim id="sidebar-toggle" className="max-[699px]:hidden" aria-label="Show or Hide Browser" onPress={act.toggleSidebar}>
        <Icon name="sidebar" size={20} />
      </Tool>
      <div className={cx("title flex flex-col max-w-80 shrink", "leading-[1.2]", n < FOLDS ? "min-w-[72px]" : "min-w-[60px]")}>
        {/* Just the name: other projects are in the browser's Projects section (Leo dropped the "‹ Projects" link, 2026-10-28). */}
        {naming !== null
          ? <input id="project-name-field" autoFocus value={naming} maxLength={120} aria-label="Project name" onFocus={(e) => e.target.select()}
              onChange={(e) => setNaming(e.target.value)} onBlur={() => { if (!cancel.current) void act.renameProject(naming); cancel.current = false; setNaming(null); }}
              onKeyDown={(e) => { e.stopPropagation(); if (e.key === "Enter") e.currentTarget.blur(); if (e.key === "Escape") { cancel.current = true; e.currentTarget.blur(); } }}
              className="h-ctl-xs -ml-1 px-1 w-56 max-w-full bg-lane text-text text-base font-medium border-0 outline-none rounded-1 shadow-[inset_0_0_0_1px_rgba(255,255,255,0.3)]" />
          : <span id="project-name" data-info={`${app.projectName()}: this project.${renamable ? " Double-click to rename it." : ""}`}
              onDoubleClick={() => { if (renamable) setNaming(app.projectName()); }}
              className="font-medium line-clamp-2 [overflow-wrap:anywhere]">{app.projectName()}</span>}
      </div>
      <Seg role="group" aria-label="Transport">
        <Tip text="Play (Space)"><Button id="play" data-midi="play" aria-label="Play" aria-keyshortcuts="Space" className={cx(segBtn, "[&.on]:bg-sel [&.on]:shadow-seg")} onPress={act.play}>
          <Icon name="play" />
        </Button></Tip>
        <Tip text="Stop. Click again (or double-click) to go back to the start."><Button id="stop" data-midi="stop" aria-label="Stop" className={cx(segBtn, "max-[699px]:hidden")} onPress={act.stop}>
          <Icon name="stop" />
        </Button></Tip>
        {RECORDING && <Tip text="Record a take on the armed track, or on a new track (R)"><Button id="record" aria-label="Record a take on the armed track, or on a new track" isDisabled={!app.canEdit() || rec.saving}
          className={cx(segBtn, rec.on ? "on bg-red [&_svg]:fill-white [&_svg]:animate-[rec-blink_1s_steps(2)_infinite] motion-reduce:[&_svg]:animate-none" : "[&_svg]:fill-red")}
          onPress={act.record}>
          <Icon name="record" />
        </Button></Tip>}
      </Seg>
      {/* Captions under the loop fields: full words, no hover needed (Leo 2026-10-27). The loop is the arrangement's, so the Session View hides it but keeps its room: the position doesn't jump on Tab. */}
      {/* The captions hang under the fields, so the fields line up with the other boxes (Leo 2026-10-28). */}
      <div className={cx("relative max-[699px]:hidden", st.view === "session" && "invisible")} aria-hidden={st.view === "session" || undefined}>
      <Seg role="group" aria-label="Loop">
        {n < LOOP_AT && <LoopField which="start" />}
        <Tip text="Loop On or Off (L)"><ToggleButton id="loop" data-midi="loop" aria-label="Loop" aria-keyshortcuts="L" isSelected={st.loop.on} onChange={act.toggleLoop}
          className={cx(segBtn, "data-selected:bg-accent data-selected:text-white")}>
          <Icon name="loop" />
        </ToggleButton></Tip>
        {n < LOOP_AT && <LoopField which="length" />}
      </Seg>
      <div aria-hidden className="absolute left-0 top-full flex gap-0.5 px-0.5 text-micro leading-[10px] text-text3 text-center pointer-events-none">
        {n < LOOP_AT && <span className="w-[50px]">Start</span>}<span className="w-9">Loop</span>{n < LOOP_AT && <span className="w-[50px]">Length</span>}
      </div>
      </div>
      <div className="lcd flex items-center h-ctl rounded-2 bg-lane shadow-[inset_0_0_0_1px_var(--color-seg)] px-1">
        <Tip text="Position: click to switch bars and time"><Button id="position"
          className={cx("lbl h-seg border-0 bg-transparent text-text font-medium text-title tracking-[0.4px]", n < FOLDS ? "min-w-[92px]" : "min-w-[72px]")} onPress={act.toggleClock} /></Tip>
        <span className="w-px h-4 bg-seg max-[699px]:hidden" />
        <label className="cap flex items-baseline gap-1 px-2 text-text2 max-[699px]:hidden"><Tempo /><span className="text-xs">BPM</span></label>
        <span className="w-px h-4 bg-seg max-[699px]:hidden" />
        <Sig />
      </div>
      <ToolbarTimecode />
      <LaunchQuantize />
      {/* A neutral pop-up button as on the Mac: blue is for what is on or selected. Snap is the timeline's. */}
      {st.view !== "session" && <Select id="snap" small className="flex-none max-[699px]:hidden" label="Snap value" value={st.snap} onChange={act.setSnap}
        options={app.model.video() ? [...SNAP.slice(0, -1), { id: "frame", label: "Frame" }, SNAP[SNAP.length - 1]] : SNAP}
        prefix={n < SNAP_AT ? <span className="lbl text-text2">Snap</span> : undefined} />}
      {st.view !== "session" && n < AVATARS_AT && <Select id="nudge" small className="flex-none max-[699px]:hidden" label="Nudge amount: what the arrow keys move clips by" value={st.nudge} onChange={act.setNudge}
        options={app.model.video() ? [...NUDGE, { id: "frame", label: "1 Frame" }] : NUDGE}
        prefix={n < SNAP_AT ? <span className="lbl text-text2">Nudge</span> : undefined} />}
      <span className="flex-1" />
      <span id="people" className="flex items-center max-[699px]:hidden">
        {people.slice(0, shown).map(([k, p], i) => (
          <Avatar key={k} name={p.user} title={`${p.user}${k === sync.me ? " (you)" : ""}`} color={PEOPLE[p.colorIdx % 12]} ring="var(--color-panel)" className={i ? "-ml-1.5" : ""} />
        ))}
        {people.length > shown && <span className="avatar -ml-1.5 h-6 min-w-6 px-1 rounded-full grid place-items-center text-xs font-medium bg-ctl text-white border-2 border-panel">+{people.length - shown}</span>}
      </span>
      <span className="contents max-[699px]:hidden"><AudioMenu caption={n < AUDIO_AT} /></span>
      {!folded.has("midi") && <Tip text={`MIDI Map Mode: map your controller's knobs, faders and buttons (${keyLabel("Alt+M")})`}><ToolToggle id="midi-toggle" className="max-[699px]:hidden" isSelected={app.midi.mapping} onChange={() => act.midiMap()}>MIDI</ToolToggle></Tip>}
      {!folded.has("fx") && <Tip text={`Track View: the selected track and its plug-ins (${keyOf(app.commands, "detail")})`}><ToolToggle id="fx-toggle" className="max-[699px]:hidden" isSelected={st.fx} onChange={act.toggleFx}>Track View</ToolToggle></Tip>}
      {collab && <>
        {!collab.preview && !folded.has("comments") && <Tip text={`Comments (${keyLabel(commentKey(app.keySet()))} to add one)`}><ToolToggle id="comments-toggle" isSelected={collab.panel === "comments"} onChange={() => collab.togglePanel("comments")}>
          Comments{unread > 0 && <span id="comments-new" aria-label={`${unread} new`} className="ml-1 min-w-4 h-4 px-1 rounded-2 bg-accent text-white text-micro font-medium leading-4 tabular-nums">{unread}</span>}
        </ToolToggle></Tip>}
        {!folded.has("history") && <Tip text={`Version History (${keyLabel("Alt+H")})`}><ToolToggle id="history-toggle" isSelected={collab.panel === "history"} onChange={() => collab.togglePanel("history")}>History</ToolToggle></Tip>}
        {!collab.preview && n < CHIP_AT && <ReviewChip collab={collab} />}
        {!collab.preview && <Push id="share" primary className="max-[699px]:hidden" onPress={() => collab.openShare()}>Share</Push>}
      </>}
      {!folded.has("export") && <Tip text={`Export (${keyOf(app.commands, "export")})`}><Push id="export" onPress={act.exportDialog}>Export…</Push></Tip>}
      {!folded.has("import") && <Tip text="Audio files, a whole song from another DAW as a .dawproject file, or a video editor's sequence as an .aaf file"><Push id="import" onPress={() => file.current?.click()}>Import…</Push></Tip>}
      {more.length > 0 && <Tool dim id="toolbar-more" onPress={(e) => {
        const r = (e.target as HTMLElement).getBoundingClientRect();
        act.openMenu(r.right - 220, r.bottom + 6, more.map(({ id, ...t }) => ({ id: `more-${id}`, ...t })), e.pointerType === "keyboard");
      }}>More</Tool>}
      <input ref={file} id="file" type="file" accept="audio/*,.wav,.aif,.aiff,.flac,.mp3,.ogg,.m4a,.dawproject,.aaf" multiple hidden
        onChange={(e) => { act.importFiles(Array.from(e.target.files ?? [])); e.target.value = ""; }} />
    </header>
  );
}

/** Loop start and length in bars.beats.sixteenths, as Live's loop fields:
 * type them, drag them (a bar per 8 px, Shift a sixteenth), wheel or arrow them. */
function LoopField({ which }: { which: "start" | "length" }) {
  const { model, st, act } = useApp();
  const tpb = model.ticksPerBar(), beat = (PPQ * 4) / model.sig()[1];
  const L = st.loop, has = L.e > L.s, len = which === "length";
  const value = !has ? (len ? 4 * tpb : 0) : len ? L.e - L.s : L.s;
  // The loop is this browser's own setting with no undo step, so it follows the field as it moves.
  const set = (v: number) => { const s = len ? (has ? L.s : 0) : v, n = len ? v : has ? L.e - L.s : 4 * tpb; act.setLoop(s, s + n); };
  return (
    <Tip text={len ? "Loop length" : "Loop start"}>
      <ScrubField id={`loop-${which}`} label={len ? "Loop length, bars.beats.sixteenths" : "Loop start, bars.beats.sixteenths"}
        value={value} digits={0} min={len ? beat / 4 : 0} max={tpb * 9999} step={tpb} fine={beat / 4} perPx={tpb / 8} dragStep={tpb}
        format={(t) => fmtBars(t, tpb, beat, len)} parse={(s) => parseBars(s, tpb, beat, len)}
        className={cx("w-[50px] h-seg border-0 rounded-1 bg-transparent text-text text-sm font-medium text-center tabular-nums outline-none",
          !L.on && "text-text2")}
        onSet={set} onLive={set} />
    </Tip>
  );
}

/** Under 700 px wide (a phone, as the review page's phone layout): a lighter bar, and the panels over the timeline (App.tsx). */
function usePhone(): boolean {
  const [q] = useState(() => matchMedia("(max-width: 699px)"));
  const [on, setOn] = useState(q.matches);
  useEffect(() => {
    const f = () => setOn(q.matches);
    q.addEventListener("change", f);
    return () => q.removeEventListener("change", f);
  }, [q]);
  return on;
}

/** Time signature, as Live's two fields: drag, wheel, arrows or type; the bars and the grid follow. */
function Sig() {
  const { model, act, canEdit } = useApp();
  const [n, d] = model.sig();
  const field = "w-[22px] border-0 bg-transparent text-text font-medium text-base outline-none";
  return (
    <span id="sig" className="cap flex items-baseline px-1.5 max-[699px]:hidden">
      <ScrubField id="sig-n" label="Beats per bar" value={n} digits={0} min={1} max={32} step={1} fine={1} perPx={0.15} disabled={!canEdit()}
        className={cx(field, "text-right")} onSet={(v) => act.setSig(v, d)} />
      <span className="text-text2 px-0.5">/</span>
      {/* The beat's note value: 1, 2, 4, 8, 16 or 32 (stepped as a power of two). */}
      <ScrubField id="sig-d" label="Beat note value" value={Math.log2(d)} digits={0} min={0} max={5} step={1} fine={1} perPx={0.05} disabled={!canEdit()}
        format={(v) => String(2 ** Math.round(v))} parse={(s) => { const x = Math.log2(Number(s)); return Number.isInteger(x) && x >= 0 && x <= 5 ? x : null; }}
        className={cx(field, "text-left")} onSet={(v) => act.setSig(n, 2 ** Math.round(v))} />
    </span>
  );
}

/** Tempo field: type it, drag it, wheel it or arrow it (C1). */
function Tempo() {
  const { model, act } = useApp();
  return (
    <ScrubField id="bpm" label="Tempo in BPM" value={model.bpm()} digits={2} min={20} max={999} step={1} fine={0.01}
      className="w-[54px] border-0 bg-transparent text-text font-medium text-base text-right outline-none" onSet={(v) => void act.setTempo(v)} />
  );
}

/**
 * A reviewer's toolbar (Leo 2026-10-28, review mode): what was sent, play and
 * stop, the position and Comments. Reviewers only comment: no approvals (Leo
 * 2026-10-28). Nothing that opens the project's tools.
 */
function ReviewBar({ collab }: { collab: Collab | null }) {
  const { act } = useApp();
  const r = collab?.reviewer ?? REVIEW!.data;
  return (
    <header id="toolbar" className="review h-toolbar flex-none flex items-center gap-2 px-3 bg-panel border-b border-line shadow-[inset_0_-1px_0_rgba(255,255,255,0.04)]">
      <div className="title flex flex-col min-w-0 shrink leading-[1.2]">
        <span className="text-xs text-text2 whitespace-nowrap">{r.project}</span>
        <span id="project-name" className="font-medium line-clamp-2 [overflow-wrap:anywhere]">{reviewTitle(r)}</span>
      </div>
      <Seg role="group" aria-label="Transport">
        <Button id="play" aria-label="Play" aria-keyshortcuts="Space" className={cx(segBtn, "[&.on]:bg-sel [&.on]:shadow-seg")} onPress={act.play}><Icon name="play" /></Button>
        <Button id="stop" aria-label="Stop" className={segBtn} onPress={act.stop}><Icon name="stop" /></Button>
      </Seg>
      <div className="lcd flex items-center h-ctl rounded-2 bg-lane shadow-[inset_0_0_0_1px_var(--color-seg)] px-1">
        <Tip text="Position: click to switch bars and time"><Button id="position" className="lbl h-seg min-w-[92px] border-0 bg-transparent text-text font-medium text-title tracking-[0.4px]" onPress={act.toggleClock} /></Tip>
      </div>
      <ToolbarTimecode />
      <span className="flex-1" />
      <span className="text-sm text-text2 whitespace-nowrap">For {r.me.name}</span>
      <AudioMenu caption={false} />
      {collab && <ToolToggle id="comments-toggle" isSelected={collab.panel === "comments"} onChange={() => collab.togglePanel("comments")}>Comments</ToolToggle>}
      {collab && <Push id="review-comment" onPress={() => collab.setCommentMode(true)}>+ Comment</Push>}
    </header>
  );
}

// While a mix is being made for review the chip says so; the fold only needs to know that it's there.
const chipText = (collab: Collab) => (collab.reviewJob ? "sending" : "");

function ReviewChip({ collab }: { collab: Collab }) {
  if (!collab.reviewJob) return null;
  return <Tool dim id="review-chip" className="text-sm tabular-nums" onPress={() => collab.openShare("review")}>Sending: {Math.round(collab.reviewJob.done * 100)}%</Tool>;
}
