// The info bar along the window's bottom edge (Live's Info View, Leo
// 2026-10-27): on the left what the pointer is over or the drag in progress,
// in full words; on the right sync, audio and Togeda Bridge state, then the
// Arrangement | Session switch (Cmd+=). "?" hides
// the left side's hover words. Send Feedback and Keyboard Shortcuts as
// icons (./Feedback.tsx).

import { useEffect } from "react";
import { cx } from "../../ui/kit";
import { useSignal } from "../../ui/store";
import { domInfo, info } from "../info";
import { useApp } from "./ctx";
import { REVIEW } from "../../review/data";
import { FeedbackButton, ShortcutsButton } from "./Feedback";
import { PPQ } from "../model";
import { fmtBars } from "../values";
import { ViewSwitch } from "./Session";

export function InfoBar() {
  const { ui, st } = useApp();
  useSignal(ui);
  useSignal(info.sig);
  useEffect(() => {
    const over = (ev: PointerEvent) => info.dom(domInfo(ev.target instanceof Element ? ev.target : null));
    const out = (ev: PointerEvent) => { if (!ev.relatedTarget) info.dom(""); };
    document.addEventListener("pointerover", over, true);
    document.addEventListener("pointerout", out, true);
    return () => { document.removeEventListener("pointerover", over, true); document.removeEventListener("pointerout", out, true); };
  }, []);
  const n = st.selection.length;
  const text = info.help()
    ? info.text() || (n > 1 ? `${n} clips selected` : "Point at anything to see what it does. Press ? to hide this help.")
    : "";
  return (
    <footer id="info-bar" className="h-6 flex-none flex items-center gap-4 px-3 bg-panel shadow-[inset_0_1px_0_var(--color-seg)] text-xs text-text2 min-w-0">
      <span id="info-text" className="flex-1 min-w-0 overflow-hidden whitespace-nowrap">{text}</span>
      <SelectionInfo />
      <BridgeState />
      <AudioState />
      <SyncStatus />
      <span className="flex items-center gap-1">
        <FeedbackButton />
        <ShortcutsButton />
      </span>
      {/* Arrangement | Session at the bottom right, as Bitwig's view switch: the toolbar has no room left at 1280 px. */}
      {!REVIEW && <ViewSwitch />}
    </footer>
  );
}

/** Live's status bar for a selection: where it starts and ends, how long, and for how long in time (Leo 2026-10-28). */
function SelectionInfo() {
  const { st, model, picture } = useApp();
  const clips = st.range ? [] : model.clips().filter((c) => st.selection.some((k) => k.split("@")[0] === c.id));
  const span = st.range ? [st.range.s, st.range.e] : clips.length
    ? [Math.min(...clips.map((c) => c.span.s)), Math.max(...clips.map((c) => c.span.s + model.lengthTicks(c)))] : null;
  if (!span || span[1] <= span[0]) return null;
  const [s, e] = span;
  const sec = (t: number) => model.ticksToFrames(t) / model.rate();
  const tpb = model.ticksPerBar(), beat = (PPQ * 4) / model.sig()[1];
  // Live's minutes:seconds:milliseconds
  const time = (x: number) => { const ms = Math.round(x * 1000); return `${Math.floor(ms / 60000)}:${String(Math.floor(ms / 1000) % 60).padStart(2, "0")}:${String(ms % 1000).padStart(3, "0")}`; };
  const pos = (t: number) => (st.clock === "time" ? time(sec(t)) : fmtBars(t, tpb, beat));
  const what = st.range ? "Time Selection" : clips.length === 1 ? `Clip ${clips[0].name}`.trim() : `${clips.length} Clips`;
  const tc = model.video() ? picture.track.tc(sec(s)) : null;
  return (
    <span id="info-sel" className="flex-none flex items-center gap-3 whitespace-nowrap tabular-nums">
      <span className="text-text">{what}</span>
      <span>Start: {pos(s)}</span>
      <span>End: {pos(e)}</span>
      {st.clock !== "time" && <span>Length: {fmtBars(e - s, tpb, beat, true)}</span>}
      <span>{st.clock === "time" ? "Length" : "(Duration"}: {time(sec(e) - sec(s))}{st.clock === "time" ? "" : ")"}</span>
      {tc && <span>Timecode: {tc}</span>}
    </span>
  );
}

const Dot = ({ c }: { c: string }) => <i className={cx("size-1.5 rounded-full flex-none", c)} />;

const SYNC_INFO: Record<string, string> = {
  saved: "Saved: your changes are on the server, and everyone in the project has them.",
  offline: "Offline: your changes are kept in this browser and sent when you are back online.",
  problem: "Your changes can't be saved right now: they are kept in this browser. Reload the page to try again.",
};

function SyncStatus() {
  const { sync } = useApp();
  const state = sync.statusState();
  const dot = state === "saved" ? "bg-green" : state === "offline" || state === "online" ? "bg-yellow" : state === "problem" ? "bg-red" : "bg-text3";
  return (
    <span id="sync" data-state={state} data-info={SYNC_INFO[state] ?? "Sending your changes to the server…"} className="flex items-center gap-1 whitespace-nowrap">
      <Dot c={dot} /><span id="sync-text">{sync.statusText()}</span>
    </span>
  );
}

function AudioState() {
  const a = useApp().audio();
  if (!a.started) return null;
  const ms = a.baseMs !== null && a.outputMs !== null ? ` · ${(a.baseMs + a.outputMs).toFixed(1)} ms` : "";
  return <span id="info-audio" className="whitespace-nowrap">Latency {a.mode === "low" ? "Low" : "Safe"}{ms}</span>;
}

function BridgeState() {
  const { bridge: b } = useApp();
  if (b.state === "ready") return <span id="info-bridge" className="flex items-center gap-1 whitespace-nowrap"><Dot c="bg-green" />Togeda Bridge · {b.plugins.length} plug-ins</span>;
  if (b.state === "connecting") return <span id="info-bridge" className="flex items-center gap-1 whitespace-nowrap"><Dot c="bg-text3" />Looking for Togeda Bridge…{b.access === "prompt" && " If the browser asks about apps on this device, choose Allow."}</span>;
  return null;
}
