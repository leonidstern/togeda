// Bottom panel: the Detail View (Leo 2026-10-27, as Live's): Clip View for
// the selected clip, Track View for the selected track and its plug-ins,
// switched with Alt+Shift+D. The Clip View's Process column (Alt+R) renders a
// plug-in onto the clip (ProcessView.tsx). The mixer is the Session View's (Cmd+=), as in
// Live. Takes are chosen in the arrangement's take lanes, not here.

import { useEffect, useState } from "react";
import { Button, ToggleButton } from "react-aria-components";
import { useSignal } from "../../ui/store";
import { TRACK } from "../../palette";
import { cx, fieldClass, nameBreaks, Seg, Select } from "../../ui/kit";
import { isWarped, PPQ, WARP_MODES, type Clip, type FadeShape, type WarpMode } from "../model";
import { fmtBars, parseBars } from "../values";
import { LAUNCH_Q, type SessionClip } from "../session";
import { LOOP_SECONDS } from "../tempo";
import { ClipEditor, fadesOf } from "./ClipEditor";
import { useApp } from "./ctx";
import { keyLabel } from "../keys";
import { BridgeStatus, Chain, TrackView } from "./TrackView";
import { ScrubField } from "./ScrubField";
import { PictureDock } from "./Picture";
import { ProcessColumn } from "./ProcessView";

const emptyCls = "empty flex-1 grid place-items-center text-text3";
const label = "text-text2 text-right whitespace-nowrap";
const head = "text-[11px] font-medium text-text2";

// The panel's height: drag its top edge (Live's Detail View resizes too).
const HEIGHT_KEY = "daw.detailHeight";
function useHeight(): [number, (h: number) => void] {
  // On a short screen it starts smaller, so the timeline keeps most of the room (C5).
  const [h, setH] = useState(() => {
    const fallback = Math.round(Math.max(216, Math.min(300, innerHeight * 0.3)));
    try { return Number(localStorage.getItem(HEIGHT_KEY)) || fallback; } catch { return fallback; }
  });
  return [h, (v) => {
    const n = Math.round(Math.max(160, Math.min(560, v)));
    setH(n);
    try { localStorage.setItem(HEIGHT_KEY, String(n)); } catch { /* private window */ }
  }];
}

export function Bottom() {
  const { ui, st } = useApp();
  useSignal(ui);
  const [stored, setHeight] = useHeight();
  const [, resized] = useState(0);
  useEffect(() => { const f = () => resized((n) => n + 1); addEventListener("resize", f); return () => removeEventListener("resize", f); }, []);
  const height = Math.min(stored, Math.max(160, Math.round(innerHeight * 0.45))); // never more than about half the window
  const grip = (ev: React.PointerEvent) => {
    const y0 = ev.clientY, h0 = height;
    const move = (e: PointerEvent) => setHeight(h0 + (y0 - e.clientY));
    const up = () => { removeEventListener("pointermove", move); removeEventListener("pointerup", up); };
    addEventListener("pointermove", move);
    addEventListener("pointerup", up);
  };
  if (st.detailHidden) return null;
  return (
    <section id="bottom" className="detail flex-none flex flex-col border-t border-line relative bg-side" style={{ height }}>
      {/* The resize grip, always visible (U4): a short bar on the top edge. */}
      <div aria-hidden="true" className="absolute inset-x-0 -top-1 h-2 cursor-ns-resize z-10 grid place-items-center group" onPointerDown={grip}>
        <span className="w-8 h-[3px] rounded-[1px] bg-text3/60 group-hover:bg-text2" />
      </div>
      <div className="flex-1 min-h-0 flex">
        <div className="flex-1 min-w-0 flex flex-col"><Detail /></div>
        <PictureDock />
      </div>
    </section>
  );
}

function Detail() {
  const { st, act, model, trackColor, commands, bridge, session, canEdit } = useApp();
  const view = st.fx ? "track" : "clip";
  // In the Session View the Clip View shows the selected Session clip.
  const sclip = st.view === "session" && st.sessionSel.length === 1 ? session.data.clips().find((x) => x.id === st.sessionSel[0]) : undefined;
  const ids = st.selection.map((k) => k.split("@")[0]);
  const clip = ids.length === 1 ? model.clips().find((x) => x.id === ids[0]) : undefined;
  const track = view === "track"
    ? model.track(st.selectedTrack)
    : clip && model.tracks().find((t) => t.id === clip.span.t);
  const color = view === "clip" && clip?.color !== undefined ? TRACK[clip.color] : track ? trackColor(track) : "#98989d";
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
      <div className="h-bar flex-none flex items-center gap-3 px-3 border-b border-line bg-head min-w-0">
        <Seg role="group" aria-label="Detail View">
          {(["clip", "track"] as const).map((v) => (
            <Button key={v} id={`detail-${v}`} aria-pressed={view === v} onPress={() => act.setDetail(v)}
              className={cx("lbl h-seg px-3 rounded-[1px] text-[12px] font-medium", view === v && "bg-sel text-white shadow-[0_1px_1px_rgba(0,0,0,0.3)]")}>
              {v === "clip" ? "Clip" : "Track"}
            </Button>
          ))}
        </Seg>
        {view === "clip" && sclip && (
          <span className="flex items-center gap-[7px] font-medium text-[13px] min-w-0">
            <span className="size-[9px] rounded-[1px] flex-none" style={{ background: (() => { const t = model.track(sclip.track); return t ? trackColor(t) : color; })() }} />
            <span className="line-clamp-2 [overflow-wrap:anywhere] leading-[15px]">{nameBreaks(sclip.name)}</span>
            <span className="text-text2 text-[12px] font-normal whitespace-nowrap">Session clip on {model.track(sclip.track)?.name ?? "?"}, scene {(() => { const i = session.data.scenes().findIndex((x) => x.id === sclip.scene); const n = session.data.scenes()[i]?.name; return n || String(i + 1); })()}</span>
          </span>
        )}
        {view === "clip" && !sclip && st.view !== "session" && clip && (
          <>
            <span className="flex items-center gap-[7px] min-w-0"><span className="size-[9px] rounded-[2px] flex-none" style={{ background: color }} /><ClipName key={clip.id} c={clip} /></span>
            <span className="text-text2 text-[12px] whitespace-nowrap">on {track?.name ?? "?"}</span>
            <span className="flex-1" />
            {/* Pro Tools' Clip Mute and Logic's Reverse, on the clip as in Live's title bar. */}
            <ToggleButton id="clip-mute" isSelected={!!clip.mute} isDisabled={!canEdit() || !!clip.lane} onChange={() => run("clip-mute")}
              className={cx("lbl h-ctl-sm px-2.5 border-0 rounded-[2px] text-[12px] font-medium disabled:opacity-40", clip.mute ? "bg-yellow text-ink" : "bg-ctl text-text")}>
              {clip.mute ? "Muted" : "Mute"}
            </ToggleButton>
            <Button id="clip-reverse" isDisabled={!canEdit() || !clip.blob || !!clip.lane} onPress={() => run("reverse")}
              className="lbl h-ctl-sm px-2.5 border-0 rounded-[2px] bg-ctl text-text text-[12px] data-hovered:bg-sel data-disabled:opacity-40">Reverse</Button>
            <Button className="lbl h-ctl px-2.5 rounded-[2px] text-text2 text-[12px] hover:bg-ctl" onPress={() => run("zoom-sel")}>Zoom to Clip</Button>
          </>
        )}
        {view === "track" && (
          <>
            {st.selectedTrack === "master" && <span className="flex items-center gap-[7px] font-medium text-[13px] min-w-0"><span className="size-[9px] rounded-[2px] flex-none bg-text" /><span>Main</span></span>}
            {st.selectedTrack === "master" && masterFx && <span className="text-text2 text-[12px] whitespace-nowrap">{masterFx.fx.length} plug-in{masterFx.fx.length === 1 ? "" : "s"}{masterChain ? ` · latency ${((masterChain.latency / 48000) * 1000).toFixed(1)} ms` : ""}{cpu(masterFx)}</span>}
            {track && <span className="flex items-center gap-[7px] font-medium text-[13px] min-w-0"><span className="size-[9px] rounded-[2px] flex-none" style={{ background: color }} /><span className="line-clamp-2 [overflow-wrap:anywhere] leading-[15px]">{nameBreaks(track.name)}</span></span>}
            {track && <span className="text-text2 text-[12px] whitespace-nowrap">{track.fx.length} plug-in{track.fx.length === 1 ? "" : "s"}{chain ? ` · latency ${((chain.latency / 48000) * 1000).toFixed(1)} ms` : ""}{cpu(track)}</span>}
            <span className="flex-1" />
            <BridgeStatus quiet={!track && st.selectedTrack !== "master"} />
          </>
        )}
        {/* Hiding it gives the timeline the room; the shortcut is on the button, not only in a tip (U4). */}
        <Button id="detail-hide" className="lbl h-ctl px-2.5 rounded-[2px] text-text2 text-[12px] whitespace-nowrap hover:bg-ctl flex-none ml-auto"
          onPress={() => commands.find((c) => c.id === "detail-view")?.run()}>Hide {keyLabel("Alt+D")}</Button>
      </div>
      {view === "track"
        ? st.selectedTrack === "master" ? <MasterView />
        : track ? <TrackView key={track.id} t={track} /> : <div className={emptyCls}>Select a track to see its settings and plug-ins.</div>
        : st.view === "session" ? sclip ? <SessionClipProps key={sclip.id} c={sclip} />
          : <div className={emptyCls}>{st.sessionSel.length > 1 ? `${st.sessionSel.length} clips selected` : "Select a clip to see its details."}</div>
        : clip ? <div className="flex-1 min-h-0 flex"><ClipProps key={clip.id} c={clip} /><ClipEditor clip={clip} color={color} /></div>
        : <div className={emptyCls}>{st.selection.length > 1 ? `${st.selection.length} clips selected` : "Select a clip to see its details."}</div>}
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
  const { model, media, canEdit, audioState, act, warpPending, warpFailed, playhead } = useApp();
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
  const segBpm = c.wb ?? model.bpm();
  const mode = c.warp?.mode ?? "complex";
  // Start moves the clip; End and Length trim its end, never past the audio (as dragging its edge).
  const move = (s: number) => { if (edit) model.placeClips([{ id: c.id, span: { ...c.span, s: Math.max(0, Math.round(s)) } }]); };
  const trimTo = (ticks: number) => {
    if (!edit) return;
    let n = Math.max(model.ticksToSrc(c, PPQ / 8), model.ticksToSrc(c, ticks));
    if (audio) n = Math.min(n, audio.frames - c.span.o);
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
    <div className="inspector flex-none flex border-r border-line text-[12px]">
      <div className="w-[244px] px-2.5 py-2.5 flex flex-col gap-1.5 overflow-y-auto">
        <div className={grid}>
          <label htmlFor="clip-start" className={rowLabel}>Start</label>
          <span className="flex items-center gap-1.5"><BarsField id="clip-start" label="Start, bar.beat.sixteenth: moves the clip" value={c.span.s} disabled={!edit} onSet={move} />
            <Button className={setBtn} isDisabled={!edit} onPress={() => move(playhead())} aria-label="Set Start to the playhead">Set</Button></span>
          <label htmlFor="clip-end" className={rowLabel}>End</label>
          <span className="flex items-center gap-1.5"><BarsField id="clip-end" label="End, bar.beat.sixteenth: trims the clip" value={c.span.s + len} disabled={!edit} onSet={(v) => trimTo(v - c.span.s)} />
            <Button className={setBtn} isDisabled={!edit || playhead() <= c.span.s} onPress={() => trimTo(playhead() - c.span.s)} aria-label="Set End to the playhead">Set</Button></span>
          <label htmlFor="clip-length" className={rowLabel}>Length</label>
          <span className="flex items-center gap-1.5"><BarsField id="clip-length" length label="Length, bars.beats.sixteenths: trims the clip" value={len} disabled={!edit} onSet={trimTo} /> bars</span>
          <label htmlFor="clip-gain" className={rowLabel}>Gain</label>
          <span className="flex items-center gap-1.5"><NumberField id="clip-gain" label="Clip gain in dB" value={c.gainDb} digits={1} step={0.5} fine={0.1} min={-70} max={24} disabled={!edit}
            onSet={(db) => model.setClip(c.id, { gainDb: db })} /> dB</span>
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
        {(lane || showSource) && <span className="text-text2 text-[11px] leading-[1.35]">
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
            className={cx("h-ctl-sm px-2.5 border-0 rounded-[2px] text-[12px] font-medium disabled:opacity-40", c.warp?.on ? "bg-yellow text-ink" : "bg-ctl text-text")}>
            Warp
          </ToggleButton>
          <Select id="warp-mode" label="Warp mode" small isDisabled={!edit || !c.blob} className="w-fit" value={c.warp?.mode ?? "complex"}
            options={WARP_MODES} onChange={(v) => act.warpMode(c.id, v as WarpMode)} />
        </span>
        <div className={grid}>
          <label htmlFor="seg-bpm" className={rowLabel}>Seg. BPM</label>
          <span className="flex items-center gap-1">
            <NumberField id="seg-bpm" wide label="Seg. BPM: the tempo of the clip's audio" value={segBpm} digits={2} step={1} fine={0.01} min={20} max={999} disabled={!edit || !c.blob}
              onSet={(v) => act.segBpm(c.id, v)} />
            <button type="button" className={halfDouble} disabled={!edit || !c.blob || segBpm / 2 < 20} onClick={() => act.segBpm(c.id, segBpm / 2)}>÷2</button>
            <button type="button" className={halfDouble} disabled={!edit || !c.blob || segBpm * 2 > 999} onClick={() => act.segBpm(c.id, segBpm * 2)}>×2</button>
          </span>
          {warped && <>
            <span className={rowLabel}>Speed</span>
            <span id="warp-speed">{c.wm.length ? "Along its markers" : `${speed.toFixed(2)}×`}{rendering ? ", rendering…" : ""}</span>
            {warpFailed(c) && <span id="warp-failed" className="col-span-2 text-text2 text-[11px] leading-[1.35]">Couldn't stretch this audio to the project tempo.</span>}
            <label htmlFor="warp-transpose" className={rowLabel}>Transpose</label>
            {mode === "repitch"
              ? <span className="text-text2">Follows the speed</span>
              : <span className="flex items-center gap-1.5"><NumberField id="warp-transpose" label="Transpose in semitones" value={c.warp?.transpose ?? 0} digits={0} step={1} fine={1}
                  min={-48} max={48} disabled={!edit} onSet={(v) => act.warpSet(c.id, { transpose: Math.round(v) })} /> st</span>}
            {mode === "complex" && <>
              <span className={rowLabel}>Formants</span>
              <ToggleButton id="warp-formants" aria-label="Keep formants when transposed" isSelected={!!c.warp?.formants} isDisabled={!edit}
                onChange={(on) => act.warpSet(c.id, { formants: on })}
                className={cx("h-ctl-sm w-fit px-2.5 border-0 rounded-[2px] text-[12px] font-medium disabled:opacity-40", c.warp?.formants ? "bg-yellow text-ink" : "bg-ctl text-text")}>
                {c.warp?.formants ? "Kept" : "Off"}
              </ToggleButton>
            </>}
            <span className={rowLabel}>Markers</span>
            <span className="flex items-center gap-1.5">
              {c.wm.length || "None"}
              {c.wm.length > 0 && <button type="button" id="warp-straighten" className={cx(halfDouble, "whitespace-nowrap")} disabled={!edit}
                onClick={() => model.setWarpMarkers(c.id, [], audio?.frames)}>Remove all</button>}
            </span>
            <span className={rowLabel}>Beats</span>
            <button type="button" id="warp-auto" className={cx(halfDouble, "w-fit whitespace-nowrap")} disabled={!edit} onClick={() => act.autoWarp(c.id)}>Auto-Warp</button>
          </>}
        </div>
        {warped && <span className="text-text2 text-[11px] leading-[1.35]">Double-click the waveform to add a marker, drag to move it, double-click it to delete.</span>}
        {!c.warp?.on && !c.wb && (audio?.frames ?? 0) / 48000 > LOOP_SECONDS && <span id="warp-offer" className="text-text2 text-[11px] leading-[1.35]">
          Plays at its own speed. Press Warp to find its beats and follow the project tempo.</span>}
      </div>
      <div className="w-px my-2.5 bg-seg flex-none" />
      <ProcessColumn c={c} />
    </div>
  );
}
const grid = "grid grid-cols-[56px_minmax(0,1fr)] gap-x-1.5 gap-y-1.5 items-center";
const rowLabel = "text-text2 whitespace-nowrap";
const halfDouble = "h-ctl-sm px-1.5 border-0 rounded-[2px] bg-ctl text-text text-[12px] disabled:opacity-40";
const setBtn = "h-ctl-sm px-2 border-0 rounded-[2px] bg-ctl text-text text-[12px] outline-none data-hovered:bg-sel data-disabled:opacity-40 data-focus-visible:outline-2 data-focus-visible:outline-accent/55";

/** A place or length in bars.beats.sixteenths, typed or dragged (Start, End, Length). */
function BarsField({ id, label, value, length, disabled, onSet }: { id: string; label: string; value: number; length?: boolean; disabled: boolean; onSet: (v: number) => void }) {
  const { model } = useApp();
  const tpb = model.ticksPerBar(), beat = (PPQ * 4) / model.sig()[1];
  return <ScrubField id={id} label={label} value={value} digits={0} min={length ? beat / 4 : 0} max={tpb * 9999} step={tpb} fine={beat / 4} perPx={tpb / 8} dragStep={beat}
    format={(t) => fmtBars(t, tpb, beat, length)} parse={(v) => parseBars(v, tpb, beat, length)} disabled={disabled} onSet={onSet}
    className="w-[72px] h-ctl-sm bg-lane border-0 rounded-[2px] px-2 text-[12px] shadow-[inset_0_0_0_1px_var(--color-seg)] focus:shadow-[inset_0_0_0_1px_rgba(255,255,255,0.3)] disabled:opacity-40" />;
}

/** The clip's name in the Detail View's header, typed in place (Live's title bar). */
function ClipName({ c }: { c: Clip }) {
  const { model, canEdit } = useApp();
  const [name, setName] = useState<string | null>(null);
  const v = name ?? c.name;
  const commit = () => { const n = name?.trim(); if (n && n !== c.name) model.setClip(c.id, { name: n.slice(0, 64) }); setName(null); };
  return (
    <input id="clip-name" aria-label="Clip name" value={v} disabled={!canEdit()} size={Math.max(4, Math.min(40, v.length))}
      className={cx(fieldClass, "h-ctl-sm min-w-0 text-[13px] font-medium px-1.5 rounded-[2px]")}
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
          <div className="grid grid-cols-[62px_minmax(0,1fr)] gap-x-2 gap-y-1.5 items-center text-[12px]">
            <label htmlFor="sclip-name" className={label}>Name</label>
            <input id="sclip-name" value={name ?? c.name} disabled={!edit} className={cx(fieldClass, "h-ctl-sm text-[12px] px-2 rounded-[2px]")}
              onChange={(e) => setName(e.target.value)} onBlur={commitName}
              onKeyDown={(e) => { e.stopPropagation(); if (e.key === "Enter") (e.target as HTMLInputElement).blur(); if (e.key === "Escape") setName(null); }} />
            <span className={label}>Audio</span>
            <span>{fmtBars(model.srcToTicks(c, c.n), tpb, beat, true)} bars{isWarped(c) ? `, warped from ${c.wb} BPM` : ""}</span>
            <span className={label}>Source</span>
            <span className="text-text2 truncate">{c.blob ? `${media.name(c.blob) ?? "Audio"} · ${audioState(c.blob)}` : "No audio"}</span>
            <span className={label}>By</span><span className="text-text2 truncate">{c.by || "?"}</span>
          </div>
        </div>
        <div className="w-px my-3 bg-seg flex-none" />
        <div className="w-[236px] px-3.5 py-3 flex flex-col gap-1.5 overflow-y-auto">
          <span className={head}>Launch</span>
          <div className="grid grid-cols-[62px_minmax(0,1fr)] gap-x-2 gap-y-1.5 items-center text-[12px]">
            <span className={label}>Loop</span>
            <Seg role="group" aria-label="Loop" className="w-fit">
              {([true, false] as const).map((v) => (
                <Button key={String(v)} id={`sclip-loop-${v ? "on" : "off"}`} aria-pressed={c.loop === v} isDisabled={!edit} onPress={() => session.setClip(c.id, { loop: v })}
                  className={cx("lbl h-seg px-3 rounded-[2px] text-[12px] font-medium", c.loop === v && "bg-sel text-white")}>{v ? "On" : "Off"}</Button>
              ))}
            </Seg>
            <label htmlFor="sclip-len" className={label}>Length</label>
            <span className="flex items-center gap-1.5">
              <ScrubField id="sclip-len" label="Loop length, bars.beats.sixteenths" value={c.len} digits={0} min={beat / 4} max={tpb * 999} step={tpb} fine={beat / 4} perPx={tpb / 8} dragStep={tpb}
                format={(t) => fmtBars(t, tpb, beat, true)} parse={(v) => parseBars(v, tpb, beat, true)} disabled={!edit || !c.loop}
                className="w-[64px] h-ctl-sm bg-lane border-0 rounded-[2px] px-2 text-[12px] shadow-[inset_0_0_0_1px_var(--color-seg)] disabled:opacity-40"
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
function NumberField({ id, label, value, digits, min, max, step, fine, disabled, wide, onSet }: {
  id: string; label: string; value: number; digits: number; min: number; max: number; step: number; fine: number; disabled: boolean; wide?: boolean; onSet: (v: number) => void;
}) {
  return <ScrubField id={id} label={label} value={value} digits={digits} min={min} max={max} step={step} fine={fine} disabled={disabled} onSet={onSet}
    className={cx(wide ? "w-[62px]" : "w-[52px]", "h-ctl-sm bg-lane border-0 rounded-[2px] px-2 text-[12px] shadow-[inset_0_0_0_1px_var(--color-seg)] focus:shadow-[inset_0_0_0_1px_rgba(255,255,255,0.3)] disabled:opacity-40")} />;
}

