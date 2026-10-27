// Top bar (PUX-20): sidebar, title and sync status, transport, loop, the
// position/tempo/signature display, snap, people, panel toggles, Share,
// Export and Import. The position text and the playing state are written
// by the frame loop in main.ts (#position, #play.on), not by React.

import { useRef, useState } from "react";
import { Button, ToggleButton } from "react-aria-components";
import { useSignal } from "../../ui/store";
import { Avatar, cx, Push, Seg, Tip, Tool, ToolToggle } from "../../ui/kit";
import { PEOPLE } from "../../palette";
import { keyLabel } from "../keys";
import { useApp } from "./ctx";
import { AudioMenu } from "./Audio";

const segBtn = "w-9 h-[26px] border-0 rounded-[5px] text-text flex items-center justify-center";

export function Toolbar() {
  const app = useApp();
  useSignal(app.ui);
  const { model, sync, st, rec, act } = app;
  const collab = app.collab();
  const file = useRef<HTMLInputElement>(null);
  const people: [string, { user: string; colorIdx: number }][] = [[sync.me, { user: sync.user, colorIdx: sync.colorIdx() }], ...app.others()];
  return (
    <header id="toolbar" className="h-[52px] flex-none flex items-center gap-3 px-3 bg-toolbar border-b border-line shadow-[inset_0_-1px_0_rgba(255,255,255,0.04)]">
      <Tool id="sidebar-toggle" aria-label="Show or hide the sidebar" className="!text-text2" onPress={act.toggleSidebar}>
        <svg width="18" height="14" viewBox="0 0 18 14" aria-hidden="true" className="stroke"><rect x="1" y="1" width="16" height="12" rx="2.5" /><path d="M6.5 1v12M2.8 4h2M2.8 6.5h2" /></svg>
      </Tool>
      <div className="title flex flex-col w-40 leading-[1.2]">
        <span id="project-name" className="font-semibold whitespace-nowrap overflow-hidden text-ellipsis">{app.projectName()}</span>
        <SyncStatus />
      </div>
      <Seg role="group" aria-label="Transport">
        <Tip text="Play (Space)"><Button id="play" aria-label="Play (Space)" className={cx(segBtn, "[&.on]:bg-sel [&.on]:shadow-[0_1px_1px_rgba(0,0,0,0.3)]")} onPress={act.play}>
          <svg width="11" height="12" viewBox="0 0 11 12" aria-hidden="true"><path d="M1.5 1.2c0-.6.6-.9 1.1-.6l7.6 4.8c.5.3.5.9 0 1.2L2.6 11.4c-.5.3-1.1 0-1.1-.6z" /></svg>
        </Button></Tip>
        <Tip text="Stop"><Button id="stop" aria-label="Stop" className={segBtn} onPress={act.stop}>
          <svg width="10" height="10" viewBox="0 0 10 10" aria-hidden="true"><rect x="0.5" y="0.5" width="9" height="9" rx="1.5" /></svg>
        </Button></Tip>
        <Tip text="Record a take on the armed track, or on a new track (R)"><Button id="record" aria-label="Record a take on the armed track, or on a new track" isDisabled={!app.canEdit() || rec.saving}
          className={cx(segBtn, rec.on ? "on bg-red [&_svg]:fill-white [&_svg]:animate-[rec-blink_1s_steps(2)_infinite] motion-reduce:[&_svg]:animate-none" : "[&_svg]:fill-red")}
          onPress={act.record}>
          <svg width="11" height="11" viewBox="0 0 11 11" aria-hidden="true"><circle cx="5.5" cy="5.5" r="5" /></svg>
        </Button></Tip>
      </Seg>
      <Seg role="group" aria-label="Loop">
        <Tip text="Loop (L)"><ToggleButton id="loop" aria-label="Loop (L)" isSelected={st.loop.on} onChange={act.toggleLoop}
          className={cx(segBtn, "data-selected:bg-accent data-selected:text-white")}>
          <svg width="16" height="12" viewBox="0 0 16 12" aria-hidden="true" className="stroke"><path d="M3 5V4.5A2.5 2.5 0 0 1 5.5 2H13l-2-1.5M13 7v.5A2.5 2.5 0 0 1 10.5 10H3l2 1.5" /></svg>
        </ToggleButton></Tip>
      </Seg>
      <div className="lcd flex items-center h-[30px] rounded-[7px] bg-lane shadow-[inset_0_0_0_1px_var(--color-seg)] px-1">
        <Tip text="Position: click to switch bars and time"><Button id="position"
          className="h-[26px] min-w-[92px] border-0 bg-transparent text-text font-semibold text-[15px] tracking-[0.4px]" onPress={act.toggleClock} /></Tip>
        <span className="w-px h-4 bg-seg" />
        <label className="flex items-baseline gap-1 px-2 text-text2 text-[11px]"><Tempo />BPM</label>
        <span className="w-px h-4 bg-seg" />
        <span id="sig" className="px-2 font-semibold">{model.sig().join("/")}</span>
      </div>
      <label className="popup flex items-center gap-1.5 h-[26px] rounded-md bg-ctl-raised pl-[9px] pr-1 shadow-[0_0.5px_1px_rgba(0,0,0,0.4),inset_0_0.5px_0_rgba(255,255,255,0.1)]">Snap
        <select id="snap" aria-label="Snap value" value={st.snap} onChange={(e) => act.setSnap(e.target.value)}
          className="border-0 bg-accent text-white rounded h-[18px] px-1 outline-none">
          <option value="bar">Bar</option><option value="2">1/2</option><option value="4">1/4</option>
          <option value="8">1/8</option><option value="16">1/16</option><option value="32">1/32</option>
          <option value="off">Off</option>
        </select>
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

/** Tempo field: shows the project tempo unless it is being typed in. */
function Tempo() {
  const { model, act } = useApp();
  const [typing, setTyping] = useState<string | null>(null);
  const shown = typing ?? model.bpm().toFixed(2);
  return (
    <input id="bpm" aria-label="Tempo in BPM" inputMode="decimal" value={shown}
      className="w-[54px] border-0 bg-transparent text-text font-semibold text-[13px] text-right outline-none"
      onFocus={() => setTyping(model.bpm().toFixed(2))}
      onChange={(e) => setTyping(e.target.value)}
      onBlur={() => { if (typing !== null && typing !== model.bpm().toFixed(2)) act.setTempo(Number(typing)); setTyping(null); }}
      onKeyDown={(e) => {
        if (e.key === "Enter") (e.target as HTMLInputElement).blur();
        if (e.key === "Escape") { setTyping(model.bpm().toFixed(2)); queueMicrotask(() => (e.target as HTMLInputElement).blur()); }
      }} />
  );
}
