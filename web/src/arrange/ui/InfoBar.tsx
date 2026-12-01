// The info bar along the window's bottom edge (Live's Info View, Leo
// 2026-10-27): on the left what the pointer is over or the drag in progress,
// in full words; on the right Togeda Bridge state, the Audio menu (its
// latency), sync state, then MIDI Map Mode, Send Feedback and Keyboard
// Shortcuts as icons (./Feedback.tsx), and the Arrangement | Session switch
// (Cmd+=). "?" hides the left side's hover words.

import { useEffect, useState } from "react";
import { Button } from "react-aria-components";
import { cx } from "../../ui/kit";
import { useSignal } from "../../ui/store";
import { domInfo, info } from "../info";
import { useApp } from "./ctx";
import { REVIEW } from "../../review/data";
import { FeedbackButton, MidiButton, ShortcutsButton } from "./Feedback";
import { AudioMenu } from "./Audio";
import { fmtBars, parseBars } from "../values";
import { ViewSwitch } from "./Session";
import { audioLoad } from "../media";
import type { Model } from "../model";
import { BRIDGE, BRIDGE_TITLE } from "../bridge/name";
import { inApp } from "../../app";

export function InfoBar() {
  const { ui, st, selTime } = useApp();
  useSignal(ui);
  useSignal(selTime);
  useSignal(info.sig);
  useEffect(() => {
    // The words of what is under the pointer, read again after a wheel, a drag or a key
    // changed it (a value box says its new value) without the pointer leaving it.
    let under: Element | null = null, queued = 0;
    const read = () => { queued = 0; info.dom(domInfo(under && under.isConnected ? under : null)); };
    const again = () => { if (!queued) queued = requestAnimationFrame(read); };
    const over = (ev: PointerEvent) => { under = ev.target instanceof Element ? ev.target : null; info.dom(domInfo(under)); };
    const out = (ev: PointerEvent) => { if (!ev.relatedTarget) { under = null; info.dom(""); } };
    document.addEventListener("pointerover", over, true);
    document.addEventListener("pointerout", out, true);
    const evs = ["wheel", "pointerup", "pointermove", "keyup"] as const;
    for (const e of evs) document.addEventListener(e, again, { capture: true, passive: true });
    return () => {
      document.removeEventListener("pointerover", over, true); document.removeEventListener("pointerout", out, true);
      for (const e of evs) document.removeEventListener(e, again, { capture: true });
      cancelAnimationFrame(queued);
    };
  }, []);
  const n = st.selection.length;
  const text = info.help()
    ? info.text() || (n > 1 ? `${n} clips selected` : "Point at anything to see what it does. Press ? to hide this help.")
    : "";
  return (
    <footer id="info-bar" className="h-6 flex-none flex items-center gap-4 px-3 bg-fill-2 shadow-[inset_0_1px_0_var(--color-fill-2)] text-xs text-fg-2 min-w-0">
      <span id="info-text" className="flex-1 min-w-0 overflow-hidden whitespace-nowrap">{text}</span>
      {/* Where the pointer is on the timeline (Pro Tools' Cursor display), written by main.tsx as it moves. */}
      <span id="info-pointer" className="flex-none whitespace-nowrap tabular-nums" data-info="Where the pointer is on the timeline, snapped as a click there would be" />
      <SelectionInfo />
      <FollowInfo />
      <BridgeState />
      <AudioMenu />
      <AudioLoadInfo />
      <SyncStatus />
      <span className="flex items-center gap-1">
        {!REVIEW && <MidiButton />}
        <FeedbackButton />
        <ShortcutsButton />
      </span>
      {/* Arrangement | Session at the bottom right, as Bitwig's view switch: the toolbar has no room left at 1280 px. */}
      {!REVIEW && <ViewSwitch />}
    </footer>
  );
}

/** A value in the info bar that a click opens for typing (Pro Tools' Edit Selection fields); read-only without `set`. */
function Typed({ id, label, value, set, info: words }: { id: string; label: string; value: string; set?: (v: string) => boolean; info: string }) {
  const [edit, setEdit] = useState(false);
  if (!set) return <span id={id}>{label}: {value}</span>;
  if (edit) {
    return (
      <label className="flex items-center gap-1">{label}:
        <input id={`${id}-edit`} aria-label={label} autoFocus defaultValue={value} onFocus={(e) => e.target.select()} onBlur={() => setEdit(false)}
          onKeyDown={(e) => { if (e.key === "Enter") { if (set(e.currentTarget.value)) setEdit(false); } else if (e.key === "Escape") setEdit(false); }}
          className="w-[84px] h-5 px-1 rounded-1 border-0 bg-fill-2 text-fg text-xs tabular-nums outline-none shadow-[inset_0_0_0_1px_var(--color-accent)]" />
      </label>
    );
  }
  return <Button id={id} data-info={words} onPress={() => setEdit(true)} className="h-5 px-1 -mx-1 rounded-1 border-0 bg-transparent text-fg-2 text-xs tabular-nums hover:bg-white/6">{label}: {value}</Button>;
}

/**
 * The selected clips' count, first name, start and end: one look-up per
 * selected key (a key is a clip id, or id@section for a take's piece), kept
 * until the selection or the song changes. Every clip against every key was
 * 280 ms per update with 5,000 clips selected.
 */
let spanMemo: { model: Model; sel: string[]; at: string; v: { n: number; name: string; s: number; e: number } | null } | null = null;
function selectedSpan(model: Model, selection: string[]) {
  const at = model.stamp();
  if (spanMemo?.model === model && spanMemo.sel === selection && spanMemo.at === at) return spanMemo.v;
  const seen = new Set<string>();
  let n = 0, name = "", s = Infinity, e = -Infinity;
  for (const k of selection) {
    const id = k.split("@")[0], c = seen.has(id) ? undefined : model.clipById(id);
    seen.add(id);
    if (!c) continue;
    if (!n++) name = c.name;
    s = Math.min(s, c.span.s);
    e = Math.max(e, model.clipEnd(c));
  }
  spanMemo = { model, sel: selection, at, v: n ? { n, name, s, e } : null };
  return spanMemo.v;
}

/** Live's status bar for a selection: where it starts and ends, how long, and for how long in time (Leo 2026-10-28). */
function SelectionInfo() {
  const { st, model, picture, fmtPos, parsePos, act, toast } = useApp();
  const sel = st.range ? null : selectedSpan(model, st.selection);
  const span = st.range ? [st.range.s, st.range.e] : sel ? [sel.s, sel.e] : null;
  if (!span || span[1] <= span[0]) return null;
  const [s, e] = span;
  const sec = (t: number) => model.ticksToFrames(t) / model.rate();
  // Bars through the tempo map's signatures; a length in the bars where it starts.
  const tpb = model.ticksPerBarAt(s), beat = model.beatTicksAt(s);
  // Live's minutes:seconds:milliseconds
  const time = (x: number) => { const ms = Math.round(x * 1000); return `${Math.floor(ms / 60000)}:${String(Math.floor(ms / 1000) % 60).padStart(2, "0")}:${String(ms % 1000).padStart(3, "0")}`; };
  const pos = (t: number) => (st.clock === "time" ? time(sec(t)) : fmtPos(t));
  const what = st.range ? "Time Selection" : sel!.n === 1 ? `Clip ${sel!.name}`.trim() : `${sel!.n} Clips`;
  const tc = model.video() ? picture.track.tc(sec(s)) : null;
  // A time selection's Start, End and Length can be typed (Pro Tools): clips' are read only.
  const r = st.range, hint = st.clock === "time" ? "minutes:seconds, such as 1:23.5" : "bar.beat.sixteenth, such as 17.2.3";
  const typed = (v: string, to: (t: number) => { s: number; e: number }) => {
    const t = parsePos(v);
    if (t === null || !r) { toast(`Couldn't read “${v.trim()}”: type ${hint}.`); return false; }
    const n = to(t);
    if (n.e <= n.s) { toast("The selection would end before it starts."); return false; }
    act.selectRange({ ...r, ...n });
    return true;
  };
  return (
    <span id="info-sel" className="flex-none flex items-center gap-3 whitespace-nowrap tabular-nums">
      <span className="text-fg">{what}</span>
      <Typed id="info-start" label="Start" value={pos(s)} info="Where the time selection starts: click to type a new start" set={r ? (v) => typed(v, (t) => ({ s: t, e: r.e })) : undefined} />
      <Typed id="info-end" label="End" value={pos(e)} info="Where the time selection ends: click to type a new end" set={r ? (v) => typed(v, (t) => ({ s: r.s, e: t })) : undefined} />
      {st.clock !== "time" && <Typed id="info-length" label="Length" value={fmtBars(e - s, tpb, beat, true)} info="How long the time selection is, in bars.beats.sixteenths: click to type a new length"
        set={r ? (v) => { const n = parseBars(v, tpb, beat, true); if (n === null || n <= 0) { toast(`Couldn't read “${v.trim()}”: type bars.beats.sixteenths, such as 2.0.0.`); return false; } act.selectRange({ ...r, e: r.s + n }); return true; } : undefined} />}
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

/** Your audio still uploading, the project's audio still coming in, and how much of it plays from quick copies (Pro Tools' Upload All New Changes and
 *  Download All Shared Tracks, Leo 2026-10-29): "Saved" alone said nothing about either. */
function AudioLoadInfo() {
  const { media, model } = useApp();
  const [, tick] = useState(0);
  useEffect(() => {
    let queued = 0;
    const stop = media.watch(() => { if (!queued) queued = window.setTimeout(() => { queued = 0; tick((n) => n + 1); }, 250); });
    return () => { stop(); clearTimeout(queued); };
  }, [media]);
  const clips = model.clips();
  const a = audioLoad(media, [...model.files().filter((f) => !f.deleted).map((f) => f.hash), ...clips.flatMap((c) => (c.blob ? [c.blob] : []))],
    clips.flatMap((c) => (c.blob ? [c.blob] : [])));
  const files = (n: number) => (n === 1 ? "1 file" : `${n} files`);
  const waiting = [...a.waiting].map(([who, n]) => (who ? `${n} waiting for ${who}` : `${n} waiting`)).join(", ");
  return (
    <>
      {a.up > 0 && (
        <span id="info-upload" className="flex-none whitespace-nowrap tabular-nums"
          data-info="Your audio is still uploading: collaborators can't hear it until it's up. Keep this tab open until it's done.">
          Uploading {files(a.up)}, {Math.round(a.upDone * 100)}%
        </span>
      )}
      {a.here < a.total && (
        <span id="info-loading" className="flex-none whitespace-nowrap tabular-nums"
          data-info="The project's audio still coming to this computer. A file waiting for someone arrives once that person has the project open.">
          Loading audio: {a.here} of {files(a.total)}{waiting ? `, ${waiting}` : ""}
        </span>
      )}
      {a.quick > 0 && (
        // Quick-copy marker pick 2 (Leo 2026-11-10): how many files you hear as quick copies, while any do.
        <span id="info-quick" className="flex-none flex items-center gap-1 whitespace-nowrap tabular-nums"
          data-info={`You hear ${files(a.quick)} as quick copies (smaller, a little lower quality). The originals replace them as they download; clips that play one say "Quick copy".`}>
          <Dot c="bg-warning" />Quick copies: {files(a.quick)}
        </span>
      )}
    </>
  );
}

function SyncStatus() {
  const { sync } = useApp();
  const state = sync.statusState();
  const dot = state === "saved" ? "bg-level" : state === "offline" || state === "online" ? "bg-warning" : state === "problem" ? "bg-danger" : "bg-fg-3";
  return (
    <span id="sync" data-state={state} data-info={SYNC_INFO[state] ?? "Sending your changes to the server…"} className="flex items-center gap-1 whitespace-nowrap">
      <Dot c={dot} /><span id="sync-text">{sync.statusText()}</span>
    </span>
  );
}

/** While you follow someone's playback: who, and a way out (Space or Stop also ends it). */
function FollowInfo() {
  const { following, act } = useApp();
  const f = following();
  if (!f) return null;
  return (
    <span id="info-follow" className="flex-none flex items-center gap-1.5 whitespace-nowrap text-fg"
      data-info={`Your playhead and view follow ${f.user}'s play, stops and jumps. Space or Stop also stops following.`}>
      Following {f.user}
      <Button data-stop-follow className="h-5 px-1.5 rounded-1 border-0 bg-fill-3 text-fg text-xs cursor-default outline-none hover:brightness-110" onPress={() => act.follow(null)}>Stop Following</Button>
    </span>
  );
}

function BridgeState() {
  const { bridge: b } = useApp();
  if (b.state === "ready") return <span id="info-bridge" className="flex items-center gap-1 whitespace-nowrap"><Dot c="bg-level" />{inApp ? `Plug-ins · ${b.plugins.length}` : `${BRIDGE_TITLE} · ${b.plugins.length} plug-ins`}</span>;
  if (b.state === "connecting") return <span id="info-bridge" className="flex items-center gap-1 whitespace-nowrap"><Dot c="bg-fg-3" />Looking for {BRIDGE}…{b.access === "prompt" && " If the browser asks about apps on this device, choose Allow."}</span>;
  return null;
}
