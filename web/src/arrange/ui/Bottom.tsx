// Bottom panel: the Detail View (Leo 2026-10-27, as Live's): Clip View for
// the selected clip, Track View for the selected track and its plug-ins,
// switched with Shift+Tab; or the mixer (Alt+M). Takes are chosen in the
// arrangement's take lanes, not here.

import { useEffect, useState } from "react";
import { Button, ToggleButton } from "react-aria-components";
import { useSignal } from "../../ui/store";
import { cx, fieldClass, Seg, Select } from "../../ui/kit";
import { isWarped, MAX_RETURNS, PPQ, returnLetter, WARP_MODES, type Clip, type FadeShape, type Track, type WarpMode } from "../model";
import { fmtBars, fmtDb, fmtPan, parseBars } from "../values";
import { LAUNCH_Q, type SessionClip } from "../session";
import { LOOP_SECONDS } from "../tempo";
import { Fader, Pan, panLabel } from "./Controls";
import { ClipEditor, fadesOf } from "./ClipEditor";
import { useApp } from "./ctx";
import { keyLabel } from "../keys";
import { BridgeStatus, Chain, TrackView } from "./TrackView";
import { Sends, SendsRoom } from "./Sends";
import { ScrubField } from "./ScrubField";
import { RenameField } from "./Headers";
import { TrackIO } from "./Routing";

const emptyCls = "empty flex-1 grid place-items-center text-text3";
const label = "text-text2 text-right whitespace-nowrap";
const head = "text-[11px] font-medium text-text2";

// The panel's height: drag its top edge (Live's Detail View resizes too).
// The Mixer keeps its own height (U3): its faders need more room than the Detail View.
function useHeight(key: string, start: () => number, max: number): [number, (h: number) => void] {
  const [h, setH] = useState(() => {
    try { return Number(localStorage.getItem(key)) || start(); } catch { return start(); }
  });
  return [h, (v) => {
    const n = Math.round(Math.max(160, Math.min(max, v)));
    setH(n);
    try { localStorage.setItem(key, String(n)); } catch { /* private window */ }
  }];
}

export function Bottom() {
  const { ui, st } = useApp();
  useSignal(ui);
  // On a short screen the Detail View starts smaller, so the timeline keeps most of the room (C5).
  const detail = useHeight("daw.detailHeight", () => Math.round(Math.max(216, Math.min(300, innerHeight * 0.3))), 560);
  const mixerH = useHeight("daw.mixerHeight", () => Math.round(Math.max(300, innerHeight * 0.5)), 900);
  const [, resized] = useState(0);
  useEffect(() => { const f = () => resized((n) => n + 1); addEventListener("resize", f); return () => removeEventListener("resize", f); }, []);
  const mixer = st.mixer && st.view === "arrange"; // the Session View has its mixer under the clips
  const [stored, setHeight] = mixer ? mixerH : detail;
  // Never more than about half the window (the Mixer two thirds), so the timeline stays usable.
  const height = Math.min(stored, Math.max(160, Math.round(innerHeight * (mixer ? 0.66 : 0.45))));
  const grip = (ev: React.PointerEvent) => {
    const y0 = ev.clientY, h0 = height;
    const move = (e: PointerEvent) => setHeight(h0 + (y0 - e.clientY));
    const up = () => { removeEventListener("pointermove", move); removeEventListener("pointerup", up); };
    addEventListener("pointermove", move);
    addEventListener("pointerup", up);
  };
  if (st.detailHidden && !mixer) return null;
  return (
    <section id="bottom" className={cx("flex-none flex flex-col border-t border-line relative", mixer ? "mixer bg-bg" : "detail bg-side")} style={{ height }}>
      {/* The resize grip, always visible (U4): a short bar on the top edge. */}
      <div aria-hidden="true" className="absolute inset-x-0 -top-1 h-2 cursor-ns-resize z-10 grid place-items-center group" onPointerDown={grip}>
        <span className="w-8 h-[3px] rounded-[1px] bg-text3/60 group-hover:bg-text2" />
      </div>
      {mixer ? <div className="flex-1 min-h-0 flex gap-1.5 p-2 overflow-x-auto"><Mixer /></div> : <Detail />}
    </section>
  );
}

function Detail() {
  const { st, act, model, trackColor, commands, bridge, session } = useApp();
  const view = st.fx ? "track" : "clip";
  // In the Session View the Clip View shows the selected Session clip.
  const sclip = st.view === "session" && st.sessionSel.length === 1 ? session.data.clips().find((x) => x.id === st.sessionSel[0]) : undefined;
  const ids = st.selection.map((k) => k.split("@")[0]);
  const clip = ids.length === 1 ? model.clips().find((x) => x.id === ids[0]) : undefined;
  const track = view === "track"
    ? model.track(st.selectedTrack)
    : clip && model.tracks().find((t) => t.id === clip.span.t);
  const color = track ? trackColor(track) : "#98989d";
  const tpb = model.ticksPerBar();
  const chain = track && bridge.chains.get(track.id);
  const masterFx = st.selectedTrack === "master" ? model.masterTrack() : null;
  const masterChain = masterFx && bridge.chains.get(masterFx.id);
  return (
    <>
      <div className="h-bar flex-none flex items-center gap-3 px-3 border-b border-line bg-head min-w-0">
        <Seg role="group" aria-label="Detail view">
          {(["clip", "track"] as const).map((v) => (
            <Button key={v} id={`detail-${v}`} aria-pressed={view === v} onPress={() => act.setDetail(v)}
              className={cx("lbl h-seg px-3 rounded-[5px] text-[12px] font-medium", view === v && "bg-sel text-white shadow-[0_1px_1px_rgba(0,0,0,0.3)]")}>
              {v === "clip" ? "Clip" : "Track"}
            </Button>
          ))}
        </Seg>
        {view === "clip" && sclip && (
          <span className="flex items-center gap-[7px] font-medium text-[13px] min-w-0">
            <span className="size-[9px] rounded-[1px] flex-none" style={{ background: (() => { const t = model.track(sclip.track); return t ? trackColor(t) : color; })() }} />
            <span className="truncate">{sclip.name}</span>
            <span className="text-text2 text-[12px] font-normal whitespace-nowrap">Session clip on {model.track(sclip.track)?.name ?? "?"}, scene {(() => { const i = session.data.scenes().findIndex((x) => x.id === sclip.scene); const n = session.data.scenes()[i]?.name; return n || String(i + 1); })()}</span>
          </span>
        )}
        {view === "clip" && !sclip && st.view !== "session" && clip && (
          <>
            <span className="flex items-center gap-[7px] font-medium text-[13px] min-w-0"><span className="size-[9px] rounded-[3px] flex-none" style={{ background: color }} /><span className="truncate">{clip.name}</span></span>
            <span className="text-text2 text-[12px] whitespace-nowrap">on {track?.name ?? "?"}, bars {Math.floor(clip.span.s / tpb) + 1}–{Math.ceil((clip.span.s + model.lengthTicks(clip)) / tpb - 1e-3)}</span>
            <span className="flex-1" />
            <Button className="lbl h-ctl px-2.5 rounded-md text-text2 text-[12px] hover:bg-ctl" onPress={() => commands.find((c) => c.id === "zoom-sel")?.run()}>Zoom to Clip</Button>
          </>
        )}
        {view === "track" && (
          <>
            {st.selectedTrack === "master" && <span className="flex items-center gap-[7px] font-medium text-[13px] min-w-0"><span className="size-[9px] rounded-[3px] flex-none bg-[#e5e5e7]" /><span className="truncate">Master</span></span>}
            {st.selectedTrack === "master" && masterFx && <span className="text-text2 text-[12px] whitespace-nowrap">{masterFx.fx.length} plug-in{masterFx.fx.length === 1 ? "" : "s"}{masterChain ? ` · latency ${((masterChain.latency / 48000) * 1000).toFixed(1)} ms` : ""}</span>}
            {track && <span className="flex items-center gap-[7px] font-medium text-[13px] min-w-0"><span className="size-[9px] rounded-[3px] flex-none" style={{ background: color }} /><span className="truncate">{track.name}</span></span>}
            {track && <span className="text-text2 text-[12px] whitespace-nowrap">{track.fx.length} plug-in{track.fx.length === 1 ? "" : "s"}{chain ? ` · latency ${((chain.latency / 48000) * 1000).toFixed(1)} ms` : ""}</span>}
            <span className="flex-1" />
            <BridgeStatus quiet={!track && st.selectedTrack !== "master"} />
          </>
        )}
        {/* Hiding it gives the timeline the room; the shortcut is on the button, not only in a tip (U4). */}
        <Button id="detail-hide" className="lbl h-ctl px-2.5 rounded-md text-text2 text-[12px] whitespace-nowrap hover:bg-ctl flex-none ml-auto"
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

/** The Master's plug-ins, as Track View shows a track's (its volume is in the header and the Mixer). */
function MasterView() {
  const { model } = useApp();
  const master = model.masterTrack();
  return (
    <div className="flex-1 min-h-0 flex">
      {master ? <Chain t={master} /> : <div className={emptyCls}>Every track and return plays through the Master.</div>}
    </div>
  );
}

function ClipProps({ c }: { c: Clip }) {
  const { model, media, canEdit, fmtPos, audioState, act, warpPending } = useApp();
  const [name, setName] = useState<string | null>(null);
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
  const commitName = () => { const v = name?.trim(); if (v && v !== c.name) model.setClip(c.id, { name: v.slice(0, 64) }); setName(null); };
  // The source line only when it says something the name doesn't: another file name, or audio not ready yet.
  const srcName = c.blob ? media.name(c.blob) : undefined;
  const srcState = audioState(c.blob);
  const showSource = !c.blob || (srcName !== undefined && srcName !== c.name) || (srcState !== "Ready" && srcState !== "Demo audio");
  return (
    // One small panel, as Live's Clip View (Leo 2026-10-27): the clip and its
    // audio on the left, Warp on the right, no headings, fits the panel's height.
    <div className="inspector flex-none flex border-r border-line text-[12px]">
      <div className="w-[200px] px-2.5 py-2 flex flex-col gap-1 overflow-y-auto">
        <input id="clip-name" aria-label="Clip name" value={name ?? c.name} disabled={!edit} className={cx(fieldClass, "h-ctl-sm flex-none text-[12px] px-2 rounded-[2px]")}
          onChange={(e) => setName(e.target.value)} onBlur={commitName}
          onKeyDown={(e) => { e.stopPropagation(); if (e.key === "Enter") (e.target as HTMLInputElement).blur(); if (e.key === "Escape") setName(null); }} />
        <span className="text-text2 leading-[1.35]">
          {/* Place and length on one line, so the Shape row fits a short panel (U6). */}
          {fmtPos(c.span.s)} to {fmtPos(c.span.s + len)} · {fmtBars(len, model.ticksPerBar(), (PPQ * 4) / model.sig()[1], true)} bars
          {lane && <><br />{lane.name}{lane.by ? ` · ${lane.by}` : ""}</>}
          {showSource && <><br />Source: {c.blob ? `${srcName ?? "Audio"} · ${srcState}` : "No audio"}</>}
        </span>
        <div className={grid}>
          <label htmlFor="clip-gain" className={rowLabel}>Gain</label>
          <span className="flex items-center gap-1.5"><NumberField id="clip-gain" label="Clip gain in dB" value={c.gainDb} digits={1} step={0.5} fine={0.1} min={-70} max={24} disabled={!edit}
            onSet={(db) => model.setClip(c.id, { gainDb: db })} /> dB</span>
          <label htmlFor="fade-in" className={rowLabel}>Fade In</label>
          <span className="flex items-center gap-1.5"><NumberField id="fade-in" label="Fade in, ms" value={fadeMs(fades[0])} digits={0} step={10} fine={1} min={0} max={fadeMs(maxFrames - fades[1])} disabled={!edit}
            onSet={(v) => setFades([fadeFrames(v), fades[1], fades[2], fades[3]])} /> ms</span>
          <label htmlFor="fade-out" className={rowLabel}>Fade Out</label>
          <span className="flex items-center gap-1.5"><NumberField id="fade-out" label="Fade out, ms" value={fadeMs(fades[1])} digits={0} step={10} fine={1} min={0} max={fadeMs(maxFrames - fades[0])} disabled={!edit}
            onSet={(v) => setFades([fades[0], fadeFrames(v), fades[2], fades[3]])} /> ms</span>
          <span className={rowLabel}>Shape</span>
          {/* A bent fade (its diamond dragged) shows as Curved; picking a shape sets both fades. */}
          <Select id="fade-shape" label="Fade shape" small isDisabled={!edit} className="w-fit"
            value={typeof fades[2] === "number" || typeof fades[3] === "number" || fades[2] !== fades[3] ? "curve" : fades[2]}
            options={[{ id: "eqp", label: "Equal Power" }, { id: "lin", label: "Linear" }, { id: "curve", label: "Curved", disabled: true }]}
            onChange={(v) => { const sh = v as FadeShape; setFades([fades[0], fades[1], sh, sh]); }} />
        </div>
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
    </div>
  );
}
const grid = "grid grid-cols-[56px_minmax(0,1fr)] gap-x-1.5 gap-y-1.5 items-center";
const rowLabel = "text-text2 whitespace-nowrap";
const halfDouble = "h-ctl-sm px-1.5 border-0 rounded-[2px] bg-ctl text-text text-[12px] disabled:opacity-40";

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
            <span className={label}>Quantise</span>
            <Select id="sclip-lq" label="Launch quantise" small isDisabled={!edit} className="w-fit" value={c.lq}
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

const tb = "tb relative before:absolute before:-inset-x-[2px] before:-inset-y-[3px] before:content-[''] w-6 h-[18px] border-0 rounded-[5px] p-0 bg-ctl text-[10px] font-medium grid place-items-center";

function Mixer() {
  const { model, st, act, canEdit, trackColor } = useApp();
  const returns = model.returns();
  return (
    <>
      {model.tracks().map((t) => <Strip key={t.id} id={t.id} name={t.name} color={trackColor(t)} db={st.liveVol.get(t.id) ?? t.volumeDb} pan={st.livePan.get(t.id) ?? t.pan} t={t} />)}
      {returns.map((r, i) => <Strip key={r.id} id={r.id} name={`${returnLetter(i)} ${r.name}`} color={trackColor(r)} db={st.liveVol.get(r.id) ?? r.volumeDb} pan={st.livePan.get(r.id) ?? r.pan} t={r} />)}
      {returns.length < MAX_RETURNS && (
        <Button data-act="add-return" isDisabled={!canEdit()} onPress={act.addReturn} aria-label="New return track"
          className="add-return w-[34px] flex-none rounded-[10px] border-0 bg-head/50 text-text3 text-[11px] font-medium [writing-mode:vertical-rl] rotate-180 hover:bg-head disabled:opacity-40">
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
      {t && st.renaming === id
        ? <RenameField name={t.name} onDone={(n) => { st.renaming = null; if (n) act.rename(id, n); else act.invalidate(); }} />
        : isReturn
        ? <Button className="nm border-0 bg-transparent p-0 text-text text-[11px] font-medium max-w-full whitespace-nowrap overflow-hidden text-ellipsis hover:underline"
            aria-label={`${name}: plug-ins`} onPress={() => act.openFx(id)}>{name}</Button>
        : <span className="nm text-[11px] font-medium max-w-full whitespace-nowrap overflow-hidden text-ellipsis">{name}</span>}
      {/* Every strip keeps the I/O and sends' room, so the faders' 0 dB lines up (R1). */}
      {t?.kind === "audio" ? <TrackIO t={t} /> : <div className="io-room h-[39px] flex-none" aria-hidden="true" />}
      {t?.kind === "audio" ? <Sends t={t} /> : <SendsRoom />}
      <div className="h-5 flex items-center gap-1">{pan !== null && <><Pan id={id} pan={pan} /><span className={panLabel}>{fmtPan(pan)}</span></>}</div>
      <div className="fz flex-1 flex gap-2.5 items-stretch">
        <div className="vmeter flex gap-0.5" data-meter={id}>
          <i className="w-[5px] bg-lane rounded-[3px] relative overflow-hidden"><b className="absolute inset-x-0 bottom-0 bg-green" /></i>
          <i className="w-[5px] bg-lane rounded-[3px] relative overflow-hidden"><b className="absolute inset-x-0 bottom-0 bg-green" /></i>
        </div>
        <Fader id={id} db={db} name={name} />
      </div>
      <span className="db text-center text-text2 text-[10px] tabular-nums whitespace-nowrap">{fmtDb(db)}</span>
      {/* The master has no M/S but keeps their room, so its 0 dB lines up too. */}
      {!t && <div className="h-[18px] flex-none" aria-hidden="true" />}
      {t && (
        <div className="flex gap-[3px]">
          <ToggleButton className={cx(tb, "mute data-selected:bg-yellow data-selected:text-ink")} data-mute={id} isSelected={t.mute} onChange={() => act.mute(id)}><span className="lbl">M</span></ToggleButton>
          <ToggleButton className={cx(tb, "solo data-selected:bg-accent data-selected:text-white")} data-solo={id} isSelected={st.solo.has(id)} onChange={() => act.solo(id)}><span className="lbl">S</span></ToggleButton>
        </div>
      )}
    </div>
  );
}
