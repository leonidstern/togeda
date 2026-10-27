// Top bar (PUX-20): sidebar, title and sync status, transport, loop, the
// position/tempo/signature display, snap, people, panel toggles, Share,
// Export and Import. The position text and the playing state are written
// by the frame loop in main.ts (#position, #play.on), not by React.

import { useRef } from "react";
import { Button, ToggleButton } from "react-aria-components";
import { useSignal } from "../../ui/store";
import { Avatar, cx, Push, Seg, Tip, Tool, ToolToggle } from "../../ui/kit";
import { Icon } from "../../ui/Icon";
import { PEOPLE } from "../../palette";
import { keyLabel } from "../keys";
import { useApp } from "./ctx";
import { ScrubField } from "./ScrubField";
import { PPQ } from "../model";
import { fmtBars, parseBars } from "../values";
import { AudioMenu } from "./Audio";
import { RECORDING } from "../features";

const segBtn = "w-9 h-seg border-0 rounded-[5px] text-text flex items-center justify-center";

export function Toolbar() {
  const app = useApp();
  useSignal(app.ui);
  const { sync, st, rec, act } = app;
  const collab = app.collab();
  const file = useRef<HTMLInputElement>(null);
  const people: [string, { user: string; colorIdx: number }][] = [[sync.me, { user: sync.user, colorIdx: sync.colorIdx() }], ...app.others()];
  return (
    <header id="toolbar" className="h-[52px] flex-none flex items-center gap-2 min-[1360px]:gap-3 px-3 bg-toolbar border-b border-line shadow-[inset_0_-1px_0_rgba(255,255,255,0.04)]">
      <Tool id="sidebar-toggle" aria-label="Show or hide the sidebar" className="!text-text2" onPress={act.toggleSidebar}>
        <Icon name="sidebar" size={20} />
      </Tool>
      <div className="title flex flex-col w-40 min-w-12 shrink leading-[1.2]">
        <span id="project-name" className="font-semibold whitespace-nowrap overflow-hidden text-ellipsis">{app.projectName()}</span>
        <SyncStatus />
      </div>
      <Seg role="group" aria-label="Transport">
        <Tip text="Play (Space)"><Button id="play" aria-label="Play (Space)" className={cx(segBtn, "[&.on]:bg-sel [&.on]:shadow-[0_1px_1px_rgba(0,0,0,0.3)]")} onPress={act.play}>
          <Icon name="play" />
        </Button></Tip>
        <Tip text="Stop"><Button id="stop" aria-label="Stop" className={segBtn} onPress={act.stop}>
          <Icon name="stop" />
        </Button></Tip>
        {RECORDING && <Tip text="Record a take on the armed track, or on a new track (R)"><Button id="record" aria-label="Record a take on the armed track, or on a new track" isDisabled={!app.canEdit() || rec.saving}
          className={cx(segBtn, rec.on ? "on bg-red [&_svg]:fill-white [&_svg]:animate-[rec-blink_1s_steps(2)_infinite] motion-reduce:[&_svg]:animate-none" : "[&_svg]:fill-red")}
          onPress={act.record}>
          <Icon name="record" />
        </Button></Tip>}
      </Seg>
      {/* Captions under the loop fields: full words, no hover needed (Leo 2026-10-27). */}
      <div className="flex flex-col gap-px">
      <Seg role="group" aria-label="Loop">
        <LoopField which="start" />
        <Tip text="Loop (L)"><ToggleButton id="loop" aria-label="Loop (L)" isSelected={st.loop.on} onChange={act.toggleLoop}
          className={cx(segBtn, "data-selected:bg-accent data-selected:text-white")}>
          <Icon name="loop" />
        </ToggleButton></Tip>
        <LoopField which="length" />
      </Seg>
      <div aria-hidden className="flex gap-0.5 px-0.5 text-[10px] leading-[11px] text-text3 text-center">
        <span className="w-[50px]">Start</span><span className="w-9">Loop</span><span className="w-[50px]">Length</span>
      </div>
      </div>
      <div className="lcd flex items-center h-ctl rounded-[7px] bg-lane shadow-[inset_0_0_0_1px_var(--color-seg)] px-1">
        <Tip text="Position: click to switch bars and time"><Button id="position"
          className="lbl h-seg min-w-[92px] border-0 bg-transparent text-text font-semibold text-[15px] tracking-[0.4px]" onPress={act.toggleClock} /></Tip>
        <span className="w-px h-4 bg-seg" />
        <label className="cap flex items-baseline gap-1 px-2 text-text2"><Tempo /><span className="text-[11px]">BPM</span></label>
        <span className="w-px h-4 bg-seg" />
        <Sig />
      </div>
      {/* A neutral pop-up button as on the Mac: blue is for what is on or selected. */}
      <label className="popup relative flex items-center gap-1.5 h-ctl rounded-md bg-ctl-raised pl-2 pr-1 shadow-[0_0.5px_1px_rgba(0,0,0,0.4),inset_0_0.5px_0_rgba(255,255,255,0.1)]">
        <span className="lbl text-text2 max-[1359px]:hidden">Snap</span>
        <select id="snap" aria-label="Snap value" value={st.snap} onChange={(e) => act.setSnap(e.target.value)}
          className="cap appearance-none border-0 bg-transparent text-text font-semibold h-5 pl-0.5 pr-5">
          <option value="bar">Bar</option><option value="2">1/2</option><option value="4">1/4</option>
          <option value="8">1/8</option><option value="16">1/16</option><option value="32">1/32</option>
          <option value="off">Off</option>
        </select>
        <Icon name="updown" className="absolute right-1.5 top-1/2 -translate-y-1/2 pointer-events-none text-text2" />
      </label>
      <span className="flex-1" />
      <span id="people" className="flex items-center">
        {people.slice(0, 5).map(([k, p], i) => (
          <Avatar key={k} name={p.user} title={`${p.user}${k === sync.me ? " (you)" : ""}`} color={PEOPLE[p.colorIdx % 12]} ring="var(--color-toolbar)" className={i ? "-ml-1.5" : ""} />
        ))}
        {people.length > 5 && <span className="avatar -ml-1.5 size-6 rounded-full grid place-items-center text-[11px] font-semibold bg-ctl text-white border-2 border-toolbar">+{people.length - 5}</span>}
      </span>
      <AudioMenu />
      <Tip text={`Track View: the selected track and its plug-ins (${keyLabel("Shift+Tab")})`}><ToolToggle id="fx-toggle" isSelected={st.fx && !st.mixer} onChange={act.toggleFx}>Plug-ins</ToolToggle></Tip>
      <Tip text={`Mixer (${keyLabel("Alt+M")})`}><ToolToggle id="mixer-toggle" isSelected={st.mixer} onChange={act.toggleMixer}>Mixer</ToolToggle></Tip>
      {collab && <>
        {!collab.preview && <Tip text="Comments (C to add one)"><ToolToggle id="comments-toggle" isSelected={collab.panel === "comments"} onChange={() => collab.togglePanel("comments")}>Comments</ToolToggle></Tip>}
        <Tip text={`Version history (${keyLabel("Alt+H")})`}><ToolToggle id="history-toggle" isSelected={collab.panel === "history"} onChange={() => collab.togglePanel("history")}>History</ToolToggle></Tip>
        {!collab.preview && <Push id="share" primary onPress={() => collab.openShare()}>Share</Push>}
      </>}
      <Tip text={`Export (${keyLabel("Shift+Mod+E")})`}><Push id="export" onPress={act.exportDialog}>Export…</Push></Tip>
      <Tip text="Audio files, or a whole song from another DAW as a .dawproject file"><Push id="import" onPress={() => file.current?.click()}>Import…</Push></Tip>
      <input ref={file} id="file" type="file" accept="audio/*,.wav,.aif,.aiff,.flac,.mp3,.ogg,.m4a,.dawproject" multiple hidden
        onChange={(e) => { act.importFiles(Array.from(e.target.files ?? [])); e.target.value = ""; }} />
    </header>
  );
}

function SyncStatus() {
  const { sync } = useApp();
  const state = sync.statusState();
  const dot = state === "saved" ? "bg-green" : state === "offline" || state === "online" ? "bg-yellow" : state === "problem" ? "bg-red" : "bg-text3";
  return (
    <span id="sync" data-state={state} className="text-[11px] text-text2 flex items-center gap-[5px] whitespace-nowrap">
      <i className={cx("size-1.5 rounded-full", dot)} /><span id="sync-text">{sync.statusText()}</span>
    </span>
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
        className={cx("w-[50px] h-seg border-0 rounded-[5px] bg-transparent text-text text-[12px] font-medium text-center tabular-nums outline-none",
          !L.on && "text-text2")}
        onSet={set} onLive={set} />
    </Tip>
  );
}

/** Time signature, as Live's two fields: drag, wheel, arrows or type; the bars and the grid follow. */
function Sig() {
  const { model, act, canEdit } = useApp();
  const [n, d] = model.sig();
  const field = "w-[22px] border-0 bg-transparent text-text font-semibold text-[13px] outline-none";
  return (
    <span id="sig" className="cap flex items-baseline px-1.5">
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
      className="w-[54px] border-0 bg-transparent text-text font-semibold text-[13px] text-right outline-none" onSet={(v) => void act.setTempo(v)} />
  );
}
