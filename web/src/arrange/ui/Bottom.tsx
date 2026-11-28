// Bottom panel: the Detail View (Leo 2026-10-27, as Live's): Clip View for
// the selected clip, Track View for the selected track and its plug-ins,
// switched with its Clip | Track buttons. The Clip View's Process column (Alt+R) renders a
// plug-in onto the clip (ProcessView.tsx). The mixer is the Session View's (Cmd+=), as in
// Live. Takes are chosen in the arrangement's take lanes, not here.

import { useEffect, useRef, useState } from "react";
import { Button, ToggleButton } from "react-aria-components";
import { useSignal } from "../../ui/store";
import { C, TRACK } from "../../palette";
import { cx, fieldClass, nameBreaks, pushClass, Seg, segItem, segItemSm, segOn, Select } from "../../ui/kit";
import { holdsClips, isWarped, PPQ, WARP_MODES, type Clip, type FadeShape, type WarpMode } from "../model";
import { fmtBars, fmtDb, fmtPan, parseBars } from "../values";
import { canHold, isHeld, lanePts, targetName, toggleHold } from "../automation";
import { LAUNCH_Q, type SessionClip } from "../session";
import { fmtBpm, LOOP_SECONDS } from "../tempo";
import { ClipEditor, fadesOf } from "./ClipEditor";
import { PianoRoll } from "./PianoRoll";
import { NoteTools } from "./NoteTools";
import { useApp } from "./ctx";
import { keyLabel } from "../keys";
import { BridgeStatus, Chain, TrackView } from "./TrackView";
import { ScrubField } from "./ScrubField";
import { PictureDock } from "./Picture";
import { ProcessColumn } from "./ProcessView";

const emptyCls = "empty flex-1 grid place-items-center text-text3";
const label = "text-text2 text-right whitespace-nowrap";
const head = "text-xs font-medium text-text2";

// The least height (Leo 2026-10-28): room for a plug-in card's picture, an EQ band line and two-line knobs, in a rack
// too, and for the Clip View. Its top edge drags it taller (Leo 2026-11-28, "drag and enlarge track/clip panel"), kept
// per browser; a double-click there goes back to this.
const DETAIL_H = 304;
const HEIGHT_KEY = "togeda.detailHeight";
/** Leaves the toolbar, the ruler and a few tracks in view above it. */
const maxHeight = () => Math.max(DETAIL_H, innerHeight - 260);
const fit = (h: number) => Math.round(Math.max(DETAIL_H, Math.min(maxHeight(), h)));
const savedHeight = () => { try { const v = Number(localStorage.getItem(HEIGHT_KEY)); return Number.isFinite(v) && v > 0 ? v : DETAIL_H; } catch { return DETAIL_H; } };
const keepHeight = (h: number) => { try { localStorage.setItem(HEIGHT_KEY, String(h)); } catch { /* private window */ } };

export function Bottom() {
  const { ui, st } = useApp();
  useSignal(ui);
  const [height, setHeight] = useState(savedHeight);
  // A smaller window keeps it within reach (the saved height comes back when the window grows again).
  const [, setWin] = useState(0);
  useEffect(() => { const on = () => setWin(innerHeight); addEventListener("resize", on); return () => removeEventListener("resize", on); }, []);
  const endDrag = useRef<(() => void) | null>(null);
  useEffect(() => () => endDrag.current?.(), []);
  if (st.detailHidden) return null;
  const set = (h: number) => { const v = fit(h); setHeight(v); keepHeight(v); };
  const resize = (e: React.PointerEvent) => {
    if (e.button !== 0) return;
    e.preventDefault();
    const y0 = e.clientY, h0 = fit(height);
    const move = (ev: PointerEvent) => setHeight(fit(h0 + y0 - ev.clientY));
    const end = () => {
      removeEventListener("pointermove", move); removeEventListener("pointerup", up); removeEventListener("pointercancel", end);
      document.body.style.cursor = "";
      endDrag.current = null;
    };
    const up = (ev: PointerEvent) => { end(); keepHeight(fit(h0 + y0 - ev.clientY)); };
    document.body.style.cursor = "ns-resize";
    addEventListener("pointermove", move); addEventListener("pointerup", up); addEventListener("pointercancel", end);
    endDrag.current = end;
  };
  // The keyboard too (a window splitter): ↑ ↓ by 16 px, Shift by 64, Enter back to the least height.
  const key = (e: React.KeyboardEvent) => {
    const step = e.shiftKey ? 64 : 16;
    if (e.key === "ArrowUp") set(fit(height) + step);
    else if (e.key === "ArrowDown") set(fit(height) - step);
    else if (e.key === "Enter") set(DETAIL_H);
    else return;
    e.preventDefault(); e.stopPropagation();
  };
  return (
    <section id="bottom" className="detail flex-none flex flex-col border-t border-line relative bg-side max-[699px]:hidden" style={{ height: fit(height) }}>
      <div role="separator" aria-orientation="horizontal" aria-label="Resize the Clip and Track View" aria-valuenow={fit(height)}
        aria-valuemin={DETAIL_H} aria-valuemax={maxHeight()} data-detail-grip=""
        data-info="Drag to make the Clip and Track View taller. Double-click: back to its least height"
        tabIndex={0} onKeyDown={key}
        className="absolute inset-x-0 -top-[3px] h-[6px] cursor-ns-resize z-20 outline-none focus-visible:bg-accent" onPointerDown={resize}
        onDoubleClick={() => set(DETAIL_H)} />
      <div className="flex-1 min-h-0 flex">
        <div className="flex-1 min-w-0 flex flex-col"><Detail /></div>
        <PictureDock />
      </div>
    </section>
  );
}

/** The track whose clips the Clip View follows: a selected track that holds clips (not Main, a return or a group). */
function followTrack(model: ReturnType<typeof useApp>["model"], id: string | null): string | null {
  const t = id ? model.track(id) : undefined;
  return t && holdsClips(t) ? t.id : null;
}
/** The track's clip at a tick: under it (the top one), else the last that starts before it, else its first. */
export function trackClipAt(model: ReturnType<typeof useApp>["model"], track: string, tick: number): string | null {
  const lane = model.lane(track, null), under = lane.touching(tick, tick + 1);
  if (under.length) return under.reduce((a, b) => (b.ct > a.ct || (b.ct === a.ct && b.id > a.id) ? b : a)).id;
  let before: Clip | null = null, first: Clip | null = null;
  for (const c of lane.items) {
    if (c.span.s <= tick && (!before || c.span.s > before.span.s)) before = c;
    if (!first || c.span.s < first.span.s) first = c;
  }
  return (before ?? first)?.id ?? null;
}
/** The followed track's clip at the playhead, checked every frame and changed only when another clip is reached. */
function useTrackClip(track: string | null, playhead: () => number): string | null {
  const { model } = useApp();
  const [id, setId] = useState<string | null>(null);
  const now = track ? trackClipAt(model, track, playhead()) : null;
  useEffect(() => {
    if (!track) return;
    let raf = 0;
    const loop = () => { const k = trackClipAt(model, track, playhead()); setId((was) => (was === k ? was : k)); raf = requestAnimationFrame(loop); };
    raf = requestAnimationFrame(loop);
    return () => cancelAnimationFrame(raf);
  }, [track, model]);
  return track ? now ?? id : null;
}

function Detail() {
  const app = useApp();
  const { st, act, model, trackColor, commands, bridge, session, canEdit, ui } = app;
  const view = st.fx ? "track" : "clip";
  // In the Session View the Clip View shows the selected Session clip.
  // In the arrangement, a cell picked in the clip launcher (ui/Launcher.tsx) while no timeline clip is selected.
  const sclip = (st.view === "session" || !st.selection.length) && st.sessionSel.length === 1 ? session.data.clips().find((x) => x.id === st.sessionSel[0]) : undefined;
  const ids = st.selection.map((k) => k.split("@")[0]);
  // Several MIDI clips selected (on up to 8 tracks, Live's Multi-Clip Editing, pick 14): one piano roll shows them all
  // and edits the focused one.
  const picked = ids.map((x) => model.clipById(x)).filter((c): c is NonNullable<typeof c> => !!c);
  const multi = ids.length > 1 && picked.length === ids.length && picked.every((c) => !!c.notes) && new Set(picked.map((c) => c.span.t)).size <= 8 ? picked : null;
  // A track selected and no clip (Leo 2026-11-28, "select track as well as clips to follow playhead"): its clip
  // under the playhead, and the next one as the playhead reaches it.
  // That's when no clip is selected, or a track's header was clicked since the clips were (st.trackClick).
  const followed = view === "clip" && st.view !== "session" && (!ids.length || st.trackClick === st.selection) ? followTrack(model, st.selectedTrack) : null;
  const atHead = useTrackClip(followed, () => app.playhead());
  const clip = followed ? model.clipById(atHead ?? "") : ids.length === 1 ? model.clipById(ids[0])
    : multi ? multi.find((c) => c.id === st.rollFocus) ?? multi[0] : undefined;
  const track = view === "track"
    ? model.track(st.selectedTrack)
    : clip && model.tracks().find((t) => t.id === clip.span.t);
  const color = view === "clip" && clip?.color !== undefined ? TRACK[clip.color] : track ? trackColor(track) : C.text2;
  // Selected automation points take the Clip View (Bitwig's Inspector, Leo 2026-10-31): their time and value typed.
  const pts = view === "clip" && st.view !== "session" && st.autoSel?.ids.length ? st.autoSel : null;
  const run = (id: string) => commands.find((c) => c.id === id)?.run();
  const chain = track && bridge.chains.get(track.id);
  const masterFx = st.selectedTrack === "master" ? model.masterTrack() : null;
  const masterChain = masterFx && bridge.chains.get(masterFx.id);
  // What the track's plug-ins cost while playing (Leo 2026-10-27), the sum of the cards' figures.
  const cpu = (t: { id: string; fx: { key: string; bypass?: boolean }[] }) => {
    let sum = 0, any = false;
    for (const s of t.fx) { const v = bridge.slotLoad.get(`${t.id}|${s.key}`); if (v !== undefined && !s.bypass) { sum += v; any = true; } }
    return any ? ` · CPU ${(sum * 100).toFixed(sum < 0.1 ? 1 : 0)}%` : "";
  };
  return (
    <>
      <div className="h-bar flex-none flex items-center gap-3 px-3 border-b border-line bg-panel min-w-0">
        <Seg role="group" aria-label="Detail View">
          {(["clip", "track"] as const).map((v) => (
            <Button key={v} id={`detail-${v}`} aria-pressed={view === v} onPress={() => act.setDetail(v)}
              className={cx("lbl", segItem, view === v && segOn)}>
              {v === "clip" ? "Clip" : "Track"}
            </Button>
          ))}
        </Seg>
        {view === "clip" && sclip && (
          <span className="flex items-center gap-2 font-medium text-base min-w-0">
            <span className="size-2 rounded-1 flex-none" style={{ background: (() => { const t = model.track(sclip.track); return t ? trackColor(t) : color; })() }} />
            <span className="line-clamp-2 [overflow-wrap:anywhere] leading-[15px]">{nameBreaks(sclip.name)}</span>
            <span className="text-text2 text-sm font-normal whitespace-nowrap">Session clip on {model.track(sclip.track)?.name ?? "?"}, scene {(() => { const i = session.data.scenes().findIndex((x) => x.id === sclip.scene); const n = session.data.scenes()[i]?.name; return n || String(i + 1); })()}</span>
          </span>
        )}
        {pts && (() => {
          const owner = pts.node === model.masterId() ? "Main" : model.track(pts.node)?.name ?? "?";
          return <span className="flex items-center gap-2 min-w-0"><span className="font-medium text-base whitespace-nowrap">{targetName(pts.target, pts.node)} Automation</span>
            <span className="text-text2 text-sm whitespace-nowrap">on {owner} · {pts.ids.length === 1 ? "1 point" : `${pts.ids.length} points`}</span></span>;
        })()}
        {view === "clip" && !pts && !sclip && st.view !== "session" && clip && (
          <>
            <span className="flex items-center gap-2 min-w-0"><span className="size-2 rounded-2 flex-none" style={{ background: color }} /><ClipName key={clip.id} c={clip} /></span>
            <span className="text-text2 text-sm whitespace-nowrap">on {track?.name ?? "?"}{followed ? " · follows the playhead" : ""}</span>
            <span className="flex-1" />
            {!followed && <>
            {/* Pro Tools' Clip Mute and Logic's Reverse, on the clip as in Live's title bar. */}
            <ToggleButton id="clip-mute" isSelected={!!clip.mute} isDisabled={!canEdit() || !!clip.lane} onChange={() => run("clip-mute")}
              className={cx("lbl h-ctl-sm px-2.5 border-0 rounded-2 text-sm font-medium disabled:opacity-40", clip.mute ? "bg-yellow text-ink" : "bg-ctl text-text")}>
              {clip.mute ? "Muted" : "Mute"}
            </ToggleButton>
            <Button id="clip-reverse" isDisabled={!canEdit() || !clip.blob || !!clip.lane} onPress={() => run("reverse")}
              className="lbl h-ctl-sm px-2.5 border-0 rounded-2 bg-ctl text-text text-sm data-hovered:bg-sel data-disabled:opacity-40">Reverse</Button>
            <Button className="lbl h-ctl px-2.5 rounded-2 text-text2 text-sm hover:bg-ctl" onPress={() => run("zoom-sel")}>Zoom to Clip</Button>
            </>}
          </>
        )}
        {view === "track" && (
          <>
            {st.selectedTrack === "master" && <span className="flex items-center gap-2 font-medium text-base min-w-0"><span className="size-2 rounded-2 flex-none bg-text" /><span>Main</span></span>}
            {st.selectedTrack === "master" && masterFx && <span className="text-text2 text-sm whitespace-nowrap">{masterFx.fx.length} plug-in{masterFx.fx.length === 1 ? "" : "s"}{masterChain ? ` · latency ${((masterChain.latency / 48000) * 1000).toFixed(1)} ms` : ""}{cpu(masterFx)}</span>}
            {track && <span className="flex items-center gap-2 font-medium text-base min-w-0"><span className="size-2 rounded-2 flex-none" style={{ background: color }} /><span className="line-clamp-2 [overflow-wrap:anywhere] leading-[15px]">{nameBreaks(track.name)}</span></span>}
            {track?.vca && <span className="text-text2 text-sm whitespace-nowrap">VCA</span>}
            {track && !track.vca && <span className="text-text2 text-sm whitespace-nowrap">{track.fx.length} plug-in{track.fx.length === 1 ? "" : "s"}{chain ? ` · latency ${((chain.latency / 48000) * 1000).toFixed(1)} ms` : ""}{cpu(track)}</span>}
            <span className="flex-1" />
            <BridgeStatus quiet={!track && st.selectedTrack !== "master"} />
          </>
        )}
        {/* Hiding it gives the timeline the room; the shortcut is on the button, not only in a tip (U4). */}
        <Button id="detail-hide" className="lbl h-ctl px-2.5 rounded-2 text-text2 text-sm whitespace-nowrap hover:bg-white/6 flex-none ml-auto"
          onPress={() => commands.find((c) => c.id === "detail-view")?.run()}>Hide {keyLabel("Alt+D")}</Button>
      </div>
      {view === "track"
        ? st.selectedTrack === "master" ? <MasterView />
        : track ? <TrackView key={track.id} t={track} /> : <div className={emptyCls}>Select a track to see its settings and plug-ins.</div>
        : sclip ? <SessionClipProps key={sclip.id} c={sclip} />
        : st.view === "session" ? <div className={emptyCls}>{st.sessionSel.length > 1 ? `${st.sessionSel.length} clips selected` : "Select a clip to see its details."}</div>
        : pts ? <PointProps sel={pts} />
        // MIDI and audio stay apart (Leo 2026-11-28): a MIDI clip left on an audio track from before gets no piano roll there.
        : clip?.notes && !model.track(clip.span.t)?.midi ? <div className={emptyCls}>This MIDI clip is on an audio track. Drag it onto a MIDI track to edit its notes.</div>
        : clip?.notes ? <div className="flex-1 min-h-0 flex"><MidiProps key={clip.id} c={clip} />
            <PianoRoll clip={clip} color={color} others={multi?.filter((c) => c.id !== clip.id)} onFocus={(cid) => { st.rollFocus = cid; ui.bump(); }} /></div>
        : clip ? <div className="flex-1 min-h-0 flex"><ClipProps key={clip.id} c={clip} /><ClipEditor clip={clip} color={color} /></div>
        : <div className={emptyCls}>{st.selection.length > 1 ? `${st.selection.length} clips selected` : followed ? `${model.track(followed)?.name ?? "This track"} has no clips yet.` : "Select a clip or a track to see its details."}</div>}
    </>
  );
}

/** Main's plug-ins, as Track View shows a track's (its volume is in the header and the Session View's mixer). */
function MasterView() {
  const { model } = useApp();
  const master = model.masterTrack();
  return (
    <div className="flex-1 min-h-0 flex">
      {master ? <Chain t={master} /> : <div className={emptyCls}>Every track and return plays through the Main track.</div>}
    </div>
  );
}

function ClipProps({ c }: { c: Clip }) {
  const { model, media, canEdit, audioState, act, warpPending, warpFailed, playhead, toast, undo } = useApp();
  const edit = canEdit();
  const t = model.tracks().find((x) => x.id === c.span.t);
  const lane = c.lane ? t?.lanes.find((l) => l.id === c.lane) : undefined;
  const len = model.lengthTicks(c);
  const audio = c.blob ? media.get(c.blob) : undefined;
  const fades = fadesOf(c, audio?.frames);
  const ms = (frames: number) => Math.round((frames / 48000) * 1000);
  const setFades = (f: [number, number, FadeShape, FadeShape]) => { if (edit) model.setClip(c.id, { fades: f }); };
  const maxFrames = c.span.n;
  // Fades are kept in source frames; a warped clip plays them at its speed.
  const speed = model.warpSpeed(c);
  const fadeMs = (frames: number) => ms(frames / speed);
  const fadeFrames = (v: number) => Math.round((v / 1000) * 48000 * speed);
  const warped = isWarped(c);
  const rendering = warpPending(c);
  const segBpm = c.wb ?? model.bpmAt(c.span.s);
  const mode = c.warp?.mode ?? "complex";
  // Start trims the clip's start and End and Length its end, the audio staying where it is (as dragging an
  // edge, and Live's Clip View Start; Leo 2026-10-28: Start moved the clip). Never past the audio.
  const trimStart = (to: number) => {
    if (!edit) return;
    const o = c.span, end = o.s + model.srcToTicks(c, o.n);
    const s = Math.round(Math.min(end - PPQ / 8, Math.max(0, o.s - model.srcToTicks(c, o.o, 0), to)));
    if (s === o.s) return;
    const cut = model.ticksToSrc(c, s - o.s);
    model.placeClips([{ id: c.id, span: { ...o, s, o: o.o + cut, n: o.n - cut } }]);
  };
  const trimTo = (ticks: number) => {
    if (!edit) return;
    let n = Math.max(model.ticksToSrc(c, PPQ / 8), model.ticksToSrc(c, ticks));
    if (audio && n > audio.frames - c.span.o) {
      n = audio.frames - c.span.o;
      toast(`The audio of ${c.name} ends sooner, so End stops where the audio ends.`);
    }
    if (Math.round(n) !== c.span.n) model.placeClips([{ id: c.id, span: { ...c.span, n: Math.round(n) } }]);
  };
  // The source line only when it says something the name doesn't: another file name, or audio not ready yet.
  // A rendered clip's source is its original recording (the versions are in Clip FX).
  const src = c.pv ? c.pv.ob : c.blob;
  const srcName = src ? media.name(src) : undefined;
  const srcState = audioState(src);
  const showSource = !src || (srcName !== undefined && srcName !== c.name) || (srcState !== "Ready" && srcState !== "Demo audio");
  return (
    // One small panel, as Live's Clip View (Leo 2026-10-27): the clip on the
    // left (its name is in the header, as Live's title bar; option A of
    // https://claude.ai/artifact/7PoJ81dUfTNBS9GGt3Fm8k, Leo 2026-10-28), Warp,
    // then Clip FX. No headings; fits the panel's height.
    <div className="inspector flex-none flex border-r border-line text-sm">
      <div className="w-[244px] px-2.5 py-2.5 flex flex-col gap-1.5 overflow-y-auto">
        <div className={grid}>
          <label htmlFor="clip-start" className={rowLabel}>Start</label>
          <span className="flex items-center gap-1.5"><BarsField id="clip-start" label="Start, bar.beat.sixteenth: trims the clip's start" value={c.span.s} disabled={!edit} onSet={trimStart} />
            <Button className={setBtn} isDisabled={!edit} onPress={() => trimStart(playhead())} aria-label="Set Start to the playhead">Set</Button></span>
          <label htmlFor="clip-end" className={rowLabel}>End</label>
          <span className="flex items-center gap-1.5"><BarsField id="clip-end" label="End, bar.beat.sixteenth: trims the clip" value={c.span.s + len} disabled={!edit} onSet={(v) => trimTo(v - c.span.s)} />
            <Button className={setBtn} isDisabled={!edit || playhead() <= c.span.s} onPress={() => trimTo(playhead() - c.span.s)} aria-label="Set End to the playhead">Set</Button></span>
          <label htmlFor="clip-length" className={rowLabel}>Length</label>
          <span className="flex items-center gap-1.5"><BarsField id="clip-length" length label="Length, bars.beats.sixteenths: trims the clip" value={len} disabled={!edit} onSet={trimTo} /> bars</span>
          <label htmlFor="clip-gain" className={rowLabel}>Gain</label>
          <span className="flex items-center gap-1"><NumberField id="clip-gain" label="Clip gain in dB" value={c.gainDb} digits={1} step={0.5} fine={0.1} min={-70} max={24} disabled={!edit}
            onSet={(db) => model.setClip(c.id, { gainDb: db })} /> dB
            {/* Bitwig's step buttons (Leo 2026-10-31): a quick nudge without a drag. */}
            <span className="flex ml-auto" role="group" aria-label="Change clip gain">
              {[-6, -1, 1, 6].map((n) => <button key={n} type="button" data-gain-step={n} className={stepBtn} disabled={!edit || c.gainDb + n < -70 || c.gainDb + n > 24}
                aria-label={`${n > 0 ? "Raise" : "Lower"} clip gain by ${Math.abs(n)} dB`}
                onClick={() => undo.step(n > 0 ? "Raise Clip Gain" : "Lower Clip Gain", () => model.setClip(c.id, { gainDb: Math.round((c.gainDb + n) * 10) / 10 }))}>{n > 0 ? `+${n}` : `−${-n}`}</button>)}
            </span></span>
          <label htmlFor="fade-in" className={rowLabel}>Fade In</label>
          <span className="flex items-center gap-1.5"><NumberField id="fade-in" label="Fade in, ms" value={fadeMs(fades[0])} digits={0} step={10} fine={1} min={0} max={fadeMs(maxFrames - fades[1])} disabled={!edit}
            onSet={(v) => setFades([fadeFrames(v), fades[1], fades[2], fades[3]])} /> ms</span>
          <label htmlFor="fade-out" className={rowLabel}>Fade Out</label>
          <span className="flex items-center gap-1.5"><NumberField id="fade-out" label="Fade out, ms" value={fadeMs(fades[1])} digits={0} step={10} fine={1} min={0} max={fadeMs(maxFrames - fades[0])} disabled={!edit}
            onSet={(v) => setFades([fades[0], fadeFrames(v), fades[2], fades[3]])} /> ms
            {/* A bent fade (its diamond dragged) shows as Curved; picking a shape sets both fades. */}
            <Select id="fade-shape" label="Fade shape" small isDisabled={!edit} className="w-fit ml-auto"
              value={typeof fades[2] === "number" || typeof fades[3] === "number" || fades[2] !== fades[3] ? "curve" : fades[2]}
              options={[{ id: "eqp", label: "Equal Power" }, { id: "lin", label: "Linear" }, { id: "curve", label: "Curved", disabled: true }]}
              onChange={(v) => { const sh = v as FadeShape; setFades([fades[0], fades[1], sh, sh]); }} /></span>
        </div>
        {(lane || showSource) && <span className="text-text2 text-xs leading-[1.35]">
          {lane && <>{lane.name}{lane.by ? ` · ${lane.by}` : ""}</>}
          {lane && showSource && <br />}
          {showSource && <>Source: {src ? `${srcName ?? "Audio"} · ${srcState}` : "No audio"}</>}
        </span>}
      </div>
      <div className="w-px my-2.5 bg-seg flex-none" />
      {/* Live's Warp controls: the clip's audio follows the project tempo. An unlit Warp button: it plays at its own speed. */}
      <div className="w-[212px] px-2.5 py-2.5 flex flex-col gap-1.5 overflow-y-auto">
        <span className="flex items-center gap-1.5">
          <ToggleButton id="clip-warp" isSelected={!!c.warp?.on} isDisabled={!edit || !c.blob} onChange={(on) => act.warp(c.id, on)}
            className={cx("h-ctl-sm px-2.5 border-0 rounded-2 text-sm font-medium disabled:opacity-40", c.warp?.on ? "bg-yellow text-ink" : "bg-ctl text-text")}>
            Warp
          </ToggleButton>
          <Select id="warp-mode" label="Warp mode" small isDisabled={!edit || !c.blob} className="w-fit" value={c.warp?.mode ?? "complex"}
            options={WARP_MODES} onChange={(v) => act.warpMode(c.id, v as WarpMode)} />
        </span>
        <div className={grid}>
          <label htmlFor="seg-bpm" className={rowLabel}>Seg. BPM</label>
          <span className="flex items-center gap-1">
            <NumberField id="seg-bpm" wide label="Seg. BPM: the tempo of the clip's audio" value={segBpm} digits={2} format={fmtBpm} step={1} fine={0.01} min={20} max={999} disabled={!edit || !c.blob}
              onSet={(v) => act.segBpm(c.id, v)} />
            <button type="button" className={halfDouble} disabled={!edit || !c.blob || segBpm / 2 < 20} onClick={() => act.segBpm(c.id, segBpm / 2)}>÷2</button>
            <button type="button" className={halfDouble} disabled={!edit || !c.blob || segBpm * 2 > 999} onClick={() => act.segBpm(c.id, segBpm * 2)}>×2</button>
          </span>
          {warped && <>
            <span className={rowLabel}>Speed</span>
            <span id="warp-speed">{c.wm.length ? "Along its markers" : `${speed.toFixed(2)}×`}{rendering ? ", rendering…" : ""}</span>
            {warpFailed(c) && <span id="warp-failed" className="col-span-2 text-text2 text-xs leading-[1.35]">Couldn't stretch this audio to the project tempo.</span>}
            <label htmlFor="warp-transpose" className={rowLabel}>Transpose</label>
            {mode === "repitch"
              ? <span className="text-text2">Follows the speed</span>
              : <span className="flex items-center gap-1.5"><NumberField id="warp-transpose" label="Transpose in semitones" value={c.warp?.transpose ?? 0} digits={0} step={1} fine={1}
                  min={-48} max={48} disabled={!edit} onSet={(v) => act.warpSet(c.id, { transpose: Math.round(v) })} /> st</span>}
            {mode === "complex" && <>
              <span className={rowLabel}>Formants</span>
              <ToggleButton id="warp-formants" aria-label="Keep formants when transposed" isSelected={!!c.warp?.formants} isDisabled={!edit}
                onChange={(on) => act.warpSet(c.id, { formants: on })}
                className={cx("h-ctl-sm w-fit px-2.5 border-0 rounded-2 text-sm font-medium disabled:opacity-40", c.warp?.formants ? "bg-yellow text-ink" : "bg-ctl text-text")}>
                {c.warp?.formants ? "Kept" : "Off"}
              </ToggleButton>
            </>}
            <span className={rowLabel}>Markers</span>
            <span className="flex items-center gap-1.5">
              {c.wm.length || "None"}
              {c.wm.length > 0 && <button type="button" id="warp-straighten" className={cx(halfDouble, "whitespace-nowrap")} disabled={!edit}
                onClick={() => model.setWarpMarkers(c.id, [], audio?.frames)}>Remove All</button>}
            </span>
            <span className={rowLabel}>Beats</span>
            <button type="button" id="warp-auto" className={cx(halfDouble, "w-fit whitespace-nowrap")} disabled={!edit} onClick={() => act.autoWarp(c.id)}>Auto-Warp</button>
          </>}
        </div>
        {warped && <span className="text-text2 text-xs leading-[1.35]">Double-click the waveform to add a marker, drag to move it, double-click it to delete.</span>}
        {!c.warp?.on && !c.wb && (audio?.frames ?? 0) / 48000 > LOOP_SECONDS && <span id="warp-offer" className="text-text2 text-xs leading-[1.35]">
          Plays at its own speed. Press Warp to find its beats and follow the project tempo.</span>}
      </div>
      <div className="w-px my-2.5 bg-seg flex-none" />
      <ProcessColumn c={c} />
    </div>
  );
}
const grid = "grid grid-cols-[56px_minmax(0,1fr)] gap-x-1.5 gap-y-1.5 items-center";
const rowLabel = "text-text2 whitespace-nowrap";
// The kit's small push button (one small-button look across the app).
const halfDouble = pushClass({ small: true });
const setBtn = pushClass({ small: true });
// Four in a row beside the Gain field: the small push button, narrower.
const stepBtn = cx(pushClass({ small: true }), "!px-1 min-w-[23px] tabular-nums -ml-px first:ml-0");

/**
 * The selected automation points, typed (Bitwig's point Inspector, rec 1 of
 * the Bitwig page, Leo 2026-10-31): Time moves them (several keep their
 * spacing), Value sets them all, Hold keeps each one's value until the next
 * point. Curvature isn't here: lanes are straight lines in the engine.
 */
function PointProps({ sel }: { sel: { node: string; target: "vol" | "pan"; ids: string[] } }) {
  const { model, canEdit, undo } = useApp();
  const edit = canEdit();
  const all = lanePts(model, sel.node, sel.target);
  const picked = all.filter((p) => sel.ids.includes(p.id));
  if (!picked.length) return <div className={emptyCls}>Select automation points to see their time and value.</div>;
  const first = picked[0], vol = sel.target === "vol";
  const same = picked.every((p) => Math.abs(p.v - first.v) < 1e-6);
  const holdable = picked.some((p) => canHold(all, p.id)), held = picked.every((p) => isHeld(all, p.id));
  const moveTo = (tick: number) => {
    const dt = Math.max(Math.round(tick) - first.tick, -Math.min(...picked.map((p) => p.tick)));
    if (dt) undo.step(picked.length > 1 ? "Move Automation Points" : "Move Automation Point",
      () => model.editAuto(sel.node, sel.target, { put: picked.map((p) => ({ id: p.id, tick: p.tick + dt, v: p.v, sub: p.sub })) }));
  };
  const setValue = (v: number) => undo.step(picked.length > 1 ? "Set Automation Points" : "Set Automation Point",
    () => model.editAuto(sel.node, sel.target, { put: picked.map((p) => ({ id: p.id, tick: p.tick, v, sub: p.sub })) }));
  const field = "h-ctl-sm bg-lane border-0 rounded-2 px-2 text-sm shadow-[inset_0_0_0_1px_var(--color-seg)] focus:shadow-[inset_0_0_0_1px_rgba(255,255,255,0.3)] disabled:opacity-40";
  return (
    <div className="inspector flex-1 min-h-0 flex text-sm">
      <div className="w-[300px] px-2.5 py-2.5 flex flex-col gap-1.5 border-r border-line">
        <div className={grid}>
          <label htmlFor="point-time" className={rowLabel}>Time</label>
          <BarsField id="point-time" label={picked.length > 1 ? "Time of the first selected point, bar.beat.sixteenth: moves them all" : "Time, bar.beat.sixteenth"}
            value={first.tick} disabled={!edit} onSet={moveTo} />
          <label htmlFor="point-value" className={rowLabel}>Value</label>
          <span className="flex items-center gap-1.5">
            {vol
              ? <><ScrubField id="point-value" label="Value in dB" value={first.v} digits={1} min={-60} max={6} step={0.5} fine={0.1} reset={0} format={(v) => fmtDb(v).replace(" dB", "")}
                  parse={(t) => (/^-?inf/i.test(t.trim()) ? -60 : Number.parseFloat(t.replace(",", ".")))} disabled={!edit} onSet={setValue} className={cx("w-[60px]", field)} /> dB</>
              : <ScrubField id="point-value" label="Pan, L50 to R50" value={first.v} digits={2} min={-1} max={1} step={0.02} fine={0.02} reset={0} format={fmtPan}
                  parse={(t) => { const m = /^\s*([LRC])?\s*(\d*)/i.exec(t)!; const n = Number(m[2] || 0) / 50; return /^c/i.test(m[1] ?? "") ? 0 : /^l/i.test(m[1] ?? "") ? -n : n; }}
                  disabled={!edit} onSet={setValue} className={cx("w-[60px]", field)} />}
            {!same && <span className="text-text2 text-xs">first point; typing sets all</span>}
          </span>
          <span className={rowLabel}>Hold</span>
          <span className="flex items-center gap-1.5">
            <ToggleButton id="point-hold" isSelected={held} isDisabled={!edit || !holdable} aria-label="Hold until the next point"
              onChange={() => undo.step("Hold Automation", () => toggleHold(model, sel.node, sel.target, picked.map((p) => p.id)))}
              className={cx("h-ctl-sm px-2.5 border-0 rounded-2 text-sm font-medium disabled:opacity-40", held ? "bg-accent text-white" : "bg-ctl text-text")}>
              {held ? "On" : "Off"}
            </ToggleButton>
            <span className="text-text2 text-xs leading-[1.35]">{holdable ? "Keeps the value until the next point, then jumps." : "The last point holds already."}</span>
          </span>
        </div>
      </div>
      <p className="m-0 px-3 py-2.5 text-text2 text-xs leading-[1.4] max-w-[360px]">
        Drag points on the lane to move them, or type here. Several points move together and keep their spacing.
        Hold is also in the lane's right-click menu.
      </p>
    </div>
  );
}

/**
 * A MIDI clip's settings beside its piano roll (Live's Clip View for MIDI):
 * Start, End and Length as on an audio clip, and its loop (Live's Loop
 * button, Position and Length): on, the notes in the loop repeat over the clip.
 */
function MidiProps({ c }: { c: Clip }) {
  const { model, canEdit, playhead, undo } = useApp();
  const [tab, setTab] = useState(midiTab);
  const edit = canEdit();
  const fpt = model.midiFramesPerTick(), o = c.span.o / fpt, len = c.span.n / fpt, shift = c.span.s - o;
  const trimStart = (to: number) => {
    if (!edit) return;
    const sp = c.span, end = sp.s + len;
    const s = Math.round(Math.min(end - PPQ / 8, Math.max(0, sp.s - o, to)));
    if (s === sp.s) return;
    const cut = Math.round((s - sp.s) * fpt);
    model.placeClips([{ id: c.id, span: { ...sp, s, o: sp.o + cut, n: sp.n - cut } }]);
  };
  const trimTo = (ticks: number) => {
    if (!edit) return;
    const n = Math.round(Math.max(PPQ / 8, ticks) * fpt);
    if (n !== c.span.n) model.placeClips([{ id: c.id, span: { ...c.span, n } }]);
  };
  const loop = c.ml ?? null;
  const setLoop = (l: [number, number] | null, name: string) => { if (edit) undo.step(name, () => model.setMidiLoop(c.id, l)); };
  const notes = c.notes ?? [];
  return (
    // One panel, two tabs (Leo 2026-11-28, "combine somehow these three panels"; Live 12's clip panel): the clip, and its notes' tools.
    <div className="inspector flex-none flex flex-col w-[248px] border-r border-line text-sm">
      <Seg role="tablist" aria-label="MIDI clip settings" className="mx-2.5 mt-2 w-fit">
        {(["clip", "notes", "tools"] as const).map((k) => (
          <button key={k} type="button" role="tab" aria-selected={tab === k} data-midi-tab={k} className={cx(segItemSm, tab === k && segOn)}
            onClick={() => { midiTab = k; setTab(k); }}>{k === "clip" ? "Settings" : k === "notes" ? "Notes" : "Tools"}</button>
        ))}
      </Seg>
      {tab !== "clip" ? <NoteTools c={c} part={tab} /> : <div className="flex-1 min-h-0 px-2.5 py-2 flex flex-col gap-1.5 overflow-y-auto">
        <div className={grid}>
          <label htmlFor="clip-start" className={rowLabel}>Start</label>
          <span className="flex items-center gap-1.5"><BarsField id="clip-start" label="Start, bar.beat.sixteenth: trims the clip's start" value={c.span.s} disabled={!edit} onSet={trimStart} />
            <Button className={setBtn} isDisabled={!edit} onPress={() => trimStart(playhead())} aria-label="Set Start to the playhead">Set</Button></span>
          <label htmlFor="clip-end" className={rowLabel}>End</label>
          <span className="flex items-center gap-1.5"><BarsField id="clip-end" label="End, bar.beat.sixteenth: trims the clip" value={c.span.s + len} disabled={!edit} onSet={(v) => trimTo(v - c.span.s)} />
            <Button className={setBtn} isDisabled={!edit || playhead() <= c.span.s} onPress={() => trimTo(playhead() - c.span.s)} aria-label="Set End to the playhead">Set</Button></span>
          <label htmlFor="clip-length" className={rowLabel}>Length</label>
          <span className="flex items-center gap-1.5"><BarsField id="clip-length" length label="Length, bars.beats.sixteenths: trims the clip" value={len} disabled={!edit} onSet={trimTo} /> bars</span>
          {loop && <>
            <label htmlFor="midi-loop-start" className={rowLabel}>Loop</label>
            <BarsField id="midi-loop-start" label="Loop start, bar.beat.sixteenth" value={loop[0] + shift} disabled={!edit}
              onSet={(v) => setLoop([Math.max(0, v - shift), loop[1]], "Move Loop")} />
            <label htmlFor="midi-loop-length" className={rowLabel}>Loop Len.</label>
            <span className="flex items-center gap-1.5"><BarsField id="midi-loop-length" length label="Loop length, bars.beats.sixteenths" value={loop[1]} disabled={!edit}
              onSet={(v) => setLoop([loop[0], Math.max(PPQ / 4, v)], "Change Loop Length")} /> bars</span>
          </>}
        </div>
        <span className="flex items-center gap-1.5">
          <ToggleButton id="midi-loop" isSelected={!!loop} isDisabled={!edit}
            onChange={(on) => setLoop(on ? [o, Math.min(len, model.ticksPerBar())] : null, on ? "Loop Clip" : "Unloop Clip")}
            className={cx("h-ctl-sm px-2.5 border-0 rounded-2 text-sm font-medium disabled:opacity-40", loop ? "bg-accent text-white" : "bg-ctl text-text")}>
            Loop
          </ToggleButton>
          {/* Pick 15: agents leave the notes alone; you can still edit them. Single notes lock from the piano roll's right-click menu. */}
          <ToggleButton id="midi-agent-lock" isSelected={!!c.nl} isDisabled={!edit}
            onChange={(on) => undo.step(on ? "Lock Clip for Agents" : "Unlock Clip for Agents", () => { model.lockClipNotes(c.id, on); model.doc.commit(); })}
            className={cx("h-ctl-sm w-fit px-2.5 border-0 rounded-2 text-sm font-medium disabled:opacity-40", c.nl ? "bg-accent text-white" : "bg-ctl text-text")}>
            {c.nl ? "Locked for Agents" : "Lock for Agents"}
          </ToggleButton>
        </span>
        {/* Clip Aliases (pick 69): the clips that play these same notes. */}
        {c.alias && <span className="flex items-center gap-1.5" data-alias={c.alias}>
          <span className="min-w-0 flex-1 text-text2 text-xs leading-[1.35]">{(() => { const n = model.aliasesOf(c.id).length; return n ? `Alias: edits also change ${n === 1 ? "1 other clip" : `${n} other clips`}` : "Alias: no other clips linked"; })()}</span>
          <Button className={setBtn} data-alias-unlink isDisabled={!edit} onPress={() => undo.step("Unlink Alias", () => { model.unlinkAliases([c.id]); model.doc.commit(); })}>Unlink</Button>
        </span>}
        {/* Alternatives (pick 58): other versions of some bars kept on the clip; Use swaps one in. */}
        {!!c.alts?.length && <div className="flex flex-col gap-1" role="group" aria-label="Alternatives">
          <span className={rowLabel}>Alternatives</span>
          {c.alts.slice().reverse().map((a) => {
            const map = model.tempoMap(), b0 = Math.round(map.barAt(model.midiTickOnTimeline(c, a.s))) + 1, b1 = Math.round(map.barAt(model.midiTickOnTimeline(c, a.e)));
            return <span key={a.id} className="flex items-center gap-1.5 min-w-0">
              <span className="min-w-0 flex-1 text-text2 text-xs leading-[1.35]">{a.label}{a.by ? ` · ${a.by}` : ""} · {b1 > b0 ? `bars ${b0}–${b1}` : `bar ${b0}`}</span>
              <Button className={setBtn} data-alt-use={a.label} isDisabled={!edit} onPress={() => undo.step(`Use ${a.label}`, () => { model.useAlt(c.id, a.id); model.doc.commit(); })}>Use</Button>
            </span>;
          })}
        </div>}
        <span id="midi-count" className="text-text2 text-xs leading-[1.35]">{notes.length === 0 ? "No notes yet: double-click the grid to add one." : `${notes.length} note${notes.length === 1 ? "" : "s"}${notes.some((n) => n.lk) ? `, ${notes.filter((n) => n.lk).length} locked for agents` : ""}`} · plays a test tone</span>
      </div>}
    </div>
  );
}
/** The MIDI panel's tab, kept while the page is open. */
let midiTab: "clip" | "notes" | "tools" = "clip";

/** A place or length in bars.beats.sixteenths, typed or dragged (Start, End, Length). */
function BarsField({ id, label, value, length, disabled, onSet }: { id: string; label: string; value: number; length?: boolean; disabled: boolean; onSet: (v: number) => void }) {
  const { model } = useApp();
  const tpb = model.ticksPerBar(), beat = (PPQ * 4) / model.sig()[1];
  // Places read through the signature changes; lengths in the first bar's signature.
  return <ScrubField id={id} label={label} value={value} digits={0} min={length ? beat / 4 : 0} max={tpb * 9999} step={tpb} fine={beat / 4} perPx={tpb / 8} dragStep={beat}
    format={(t) => (length ? fmtBars(t, tpb, beat, true) : model.barsText(t))} parse={(v) => (length ? parseBars(v, tpb, beat, true) : model.parseBarsText(v))} disabled={disabled} onSet={onSet}
    className="w-[72px] h-ctl-sm bg-lane border-0 rounded-2 px-2 text-sm shadow-[inset_0_0_0_1px_var(--color-seg)] focus:shadow-[inset_0_0_0_1px_rgba(255,255,255,0.3)] disabled:opacity-40" />;
}

/** The clip's name in the Detail View's header, typed in place (Live's title bar). */
function ClipName({ c }: { c: Clip }) {
  const { model, canEdit } = useApp();
  const [name, setName] = useState<string | null>(null);
  const v = name ?? c.name;
  const commit = () => { const n = name?.trim(); if (n && n !== c.name) model.setClip(c.id, { name: n.slice(0, 64) }); setName(null); };
  return (
    <input id="clip-name" aria-label="Clip name" value={v} disabled={!canEdit()} size={Math.max(4, Math.min(40, v.length))}
      className={cx(fieldClass, "h-ctl-sm min-w-0 text-base font-medium px-1.5 rounded-2")}
      onChange={(e) => setName(e.target.value)} onBlur={commit}
      onKeyDown={(e) => { e.stopPropagation(); if (e.key === "Enter") (e.target as HTMLInputElement).blur(); if (e.key === "Escape") setName(null); }} />
  );
}

/** A Session clip's Clip View: name, gain, and how it launches (Loop, Length, Launch quantise). */
function SessionClipProps({ c }: { c: SessionClip }) {
  const { model, media, canEdit, session, audioState } = useApp();
  const edit = canEdit();
  const tpb = model.ticksPerBar(), beat = (PPQ * 4) / model.sig()[1];
  const [name, setName] = useState<string | null>(null);
  const commitName = () => { const v = name?.trim(); if (v && v !== c.name) session.data.renameClip(c.id, v); setName(null); };
  return (
    <div className="flex-1 min-h-0 flex">
      <div className="inspector flex-none flex border-r border-line">
        <div className="w-[236px] px-3.5 py-3 flex flex-col gap-1.5 overflow-y-auto">
          <span className={head}>Clip</span>
          <div className="grid grid-cols-[62px_minmax(0,1fr)] gap-x-2 gap-y-1.5 items-center text-sm">
            <label htmlFor="sclip-name" className={label}>Name</label>
            <input id="sclip-name" value={name ?? c.name} disabled={!edit} className={cx(fieldClass, "h-ctl-sm text-sm px-2 rounded-2")}
              onChange={(e) => setName(e.target.value)} onBlur={commitName}
              onKeyDown={(e) => { e.stopPropagation(); if (e.key === "Enter") (e.target as HTMLInputElement).blur(); if (e.key === "Escape") setName(null); }} />
            {c.notes ? <>
              <span className={label}>Notes</span>
              <span>{c.notes.length} in {fmtBars(model.srcToTicks(c, c.n), tpb, beat, true)} bars</span>
            </> : <>
              <span className={label}>Audio</span>
              <span>{fmtBars(model.srcToTicks(c, c.n), tpb, beat, true)} bars{isWarped(c) ? `, warped from ${c.wb} BPM` : ""}</span>
              <span className={label}>Source</span>
              <span className="text-text2 min-w-0 [overflow-wrap:anywhere]">{c.blob ? `${media.name(c.blob) ?? "Audio"} · ${audioState(c.blob)}` : "No audio"}</span>
            </>}
            <span className={label}>By</span><span className="text-text2 min-w-0 [overflow-wrap:anywhere]">{c.by || "?"}</span>
          </div>
        </div>
        <div className="w-px my-3 bg-seg flex-none" />
        <div className="w-[236px] px-3.5 py-3 flex flex-col gap-1.5 overflow-y-auto">
          <span className={head}>Launch</span>
          <div className="grid grid-cols-[62px_minmax(0,1fr)] gap-x-2 gap-y-1.5 items-center text-sm">
            <span className={label}>Loop</span>
            <Seg role="group" aria-label="Loop" className="w-fit">
              {([true, false] as const).map((v) => (
                <Button key={String(v)} id={`sclip-loop-${v ? "on" : "off"}`} aria-pressed={c.loop === v} isDisabled={!edit} onPress={() => session.setClip(c.id, { loop: v })}
                  className={cx("lbl", segItemSm, c.loop === v && segOn)}>{v ? "On" : "Off"}</Button>
              ))}
            </Seg>
            <label htmlFor="sclip-len" className={label}>Length</label>
            <span className="flex items-center gap-1.5">
              <ScrubField id="sclip-len" label="Loop length, bars.beats.sixteenths" value={c.len} digits={0} min={beat / 4} max={tpb * 999} step={tpb} fine={beat / 4} perPx={tpb / 8} dragStep={tpb}
                format={(t) => fmtBars(t, tpb, beat, true)} parse={(v) => parseBars(v, tpb, beat, true)} disabled={!edit || !c.loop}
                className="w-[64px] h-ctl-sm bg-lane border-0 rounded-2 px-2 text-sm shadow-[inset_0_0_0_1px_var(--color-seg)] disabled:opacity-40"
                onSet={(v) => session.setClip(c.id, { len: v })} /> bars
            </span>
            <span className={label}>Quantize</span>
            <Select id="sclip-lq" label="Launch Quantize" small isDisabled={!edit} className="w-fit" value={c.lq}
              options={[{ id: "global", label: `Global (${LAUNCH_Q.find((q) => q.v === session.data.launchQ())?.label})` }, ...LAUNCH_Q.map((q) => ({ id: q.v, label: q.label }))]}
              onChange={(v) => session.setClip(c.id, { lq: v })} />
          </div>
        </div>
      </div>
      <div className={emptyCls}>A launched clip loops on its track until you stop it or go Back to Arrangement. Changes here apply from its next launch.</div>
    </div>
  );
}

/** A number typed in place: saved on Return or leaving the field, if it is in range (PUX-70). */
/** wide: room for a tempo such as 127.00. */
function NumberField({ id, label, value, digits, min, max, step, fine, disabled, wide, format, onSet }: {
  id: string; label: string; value: number; digits: number; min: number; max: number; step: number; fine: number; disabled: boolean; wide?: boolean;
  format?: (v: number) => string; onSet: (v: number) => void;
}) {
  return <ScrubField id={id} label={label} value={value} digits={digits} min={min} max={max} step={step} fine={fine} disabled={disabled} format={format} onSet={onSet}
    className={cx(wide ? "w-[62px]" : "w-[52px]", "h-ctl-sm bg-lane border-0 rounded-2 px-2 text-sm shadow-[inset_0_0_0_1px_var(--color-seg)] focus:shadow-[inset_0_0_0_1px_rgba(255,255,255,0.3)] disabled:opacity-40")} />;
}

