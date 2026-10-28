// The picture track's panels (video design, sections A to C): its header
// row, the picture window (floating, docked in the Detail View, or in its own
// browser window), the toolbar's timecode and frame rate, the Spot sheet, and
// the Share the Picture sheet (section B).
// The frame loop in main.tsx writes the timecode ([data-picture-tc]) and the
// sync chip ([data-picture-sync]) each frame, so React doesn't re-render them.

import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { Button, Form } from "react-aria-components";
import { cx, fieldClass, Push, Select, Sheet } from "../../ui/kit";
import { useSignal } from "../../ui/store";
import type { Row } from "../canvas";
import { keyLabel } from "../keys";
import { framesToTc, RATES, rateId } from "../timecode";
import { useApp } from "./ctx";

const th = "th absolute inset-x-0 flex border-b overflow-hidden";
const strip = "strip w-1 my-[5px] ml-1 rounded-sm flex-none";
const small = "h-[18px] px-1.5 rounded-[1px] border-0 text-[11px] font-medium whitespace-nowrap flex-none";

/** "In Sync", "Out of Sync by 2 Frames": written by the frame loop; the dot follows data-state. */
function SyncChip({ className }: { className?: string }) {
  return (
    <span className={cx("chip inline-flex items-center gap-[5px] h-[18px] px-[7px] rounded-[1px] bg-lane text-[10.5px] whitespace-nowrap",
      "before:content-[''] before:size-[7px] before:rounded-full before:bg-green data-[state=off]:before:bg-orange data-[state=off]:shadow-[0_0_0_1px_var(--color-orange)] data-[state=none]:before:bg-text3",
      className)} data-picture-sync data-state="in">In Sync</span>
  );
}

/** The picture track's header: the file, its rate and size, where it starts, and what to do when it isn't linked here. */
export function PictureRow({ r }: { r: Row }) {
  const app = useApp();
  const { model, act, canEdit } = app;
  const { track: pic, edit } = app.picture;
  const v = model.video();
  if (!v) return null;
  const menu = (x: number, y: number, keyboard = false) => act.openMenu(x, y, edit.menu(), keyboard);
  const windowOn = pic.mode !== "hidden";
  const asks = edit.asking(), me = edit.me(), copy = model.videoCopy();
  const status = "text-text2 text-[10px] whitespace-nowrap";
  return (
    <div className={cx(th, "picture bg-th-master border-line select-none")} style={{ top: r.y, height: r.h }} data-picture-row
      onContextMenu={(e) => { e.preventDefault(); menu(e.clientX, e.clientY); }}>
      <div className={strip} style={{ background: "#e5e5e7" }} />
      <div className="body flex-1 min-w-0 px-2 py-1.5 flex flex-col justify-center gap-[3px]">
        <div className="flex items-center gap-1.5">
          <span className="name text-[12px] font-medium flex-1">Picture</span>
          {pic.state === "linked" && (
            <Button id="picture-window-toggle" aria-pressed={windowOn} className={cx(small, windowOn ? "bg-accent text-white" : "bg-seg text-text")}
              data-info={`The picture window (${keyLabel("Alt+V")})`}
              onPress={() => (pic.mode === "popout" ? pic.setMode("float") : edit.toggleWindow())}>{pic.mode === "popout" ? "Bring Back" : "Window"}</Button>
          )}
          <Button id="picture-menu" aria-label="Picture track menu" className={cx(small, "bg-seg text-text")}
            onPress={(e) => { const b = (e.target as HTMLElement).getBoundingClientRect(); menu(b.left, b.bottom + 4, e.pointerType === "keyboard"); }}>Menu</Button>
        </div>
        <span className="text-text2 text-[10px] whitespace-nowrap overflow-hidden text-ellipsis" data-picture-name>{pic.summary(v)}</span>
        {pic.sharing ? (
          <span className={status} data-picture-sharing={pic.sharing.step}>
            {pic.sharing.step === "making" ? `Making the shared copy ${Math.round(pic.sharing.done * 100)}%`
              : pic.sharing.step === "uploading" ? `Uploading the shared copy ${Math.round(pic.sharing.done * 100)}%` : "Checking the shared copy…"}
          </span>
        ) : asks.length ? (
          <span className="flex items-center gap-1.5" data-picture-asks>
            <span className="text-text text-[10px] whitespace-nowrap">{asks.map((u) => edit.nameOf(u)).join(", ")} asked for it</span>
            <Push small primary id="picture-share-asked" onPress={() => edit.openShare()}>Share…</Push>
            <Push small id="picture-asks-later" onPress={() => edit.notNowToAsks()}>Not Now</Push>
          </span>
        ) : pic.state === "linked" ? (
          <span className="flex items-center gap-1.5 text-text2 text-[10px] whitespace-nowrap">
            {pic.source !== "copy" && <span>Starts {framesToTc(v.tc, model.videoRate())}</span>}
            {pic.cutsDone !== null ? <span data-picture-cuts>Finding cuts {Math.round(pic.cutsDone * 100)}%</span> : <SyncChip />}
            {pic.source === "copy" && <Push small id="picture-link-original" onPress={() => void edit.link()}>Link Your Original…</Push>}
          </span>
        ) : pic.fetching !== null ? (
          <span className={status} data-picture-fetching>Downloading the picture {Math.round(pic.fetching * 100)}%</span>
        ) : pic.state === "permission" ? (
          <Push small primary id="picture-allow" onPress={() => void pic.allow()} className="self-start">Allow Access to {v.name.length > 18 ? "the Video" : v.name}</Push>
        ) : !copy && v.by !== me && canEdit() ? (
          <span className="flex items-center gap-1.5">
            {model.videoAsks().includes(me)
              ? <span className={status} data-picture-asked>Asked {edit.nameOf(v.by)}</span>
              : <Push small primary id="picture-ask" onPress={() => edit.askToShare()}>Ask {edit.nameOf(v.by)} to Share</Push>}
            <Push small id="picture-link" onPress={() => void edit.link()}>Link Video…</Push>
          </span>
        ) : (
          <span className="flex items-center gap-1.5">
            <Push small primary id="picture-link" onPress={() => void edit.link()}>Link Video…</Push>
            <span className="text-text3 text-[10px] whitespace-nowrap">{canEdit() ? "Not on this computer yet" : "Not on this computer"}</span>
          </span>
        )}
      </div>
    </div>
  );
}

/** Puts the picture's <video> element in this box while it is shown. */
function useVideoHost(on: boolean) {
  const { picture } = useApp();
  const host = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    if (on && host.current && picture.track.el.parentElement !== host.current) host.current.prepend(picture.track.el);
  });
  return host;
}

/** The picture over the timeline: drag its title bar to move it, its corner to size it. */
export function PictureWindow() {
  const app = useApp();
  useSignal(app.ui);
  const { model } = app;
  const pic = app.picture.track;
  const v = model.video();
  const shown = !!v && pic.state === "linked" && pic.mode === "float";
  const host = useVideoHost(shown);
  const [box, setBox] = useState(pic.box);
  useEffect(() => { if (!shown) return; const f = () => setBox((b) => ({ ...b })); addEventListener("resize", f); return () => removeEventListener("resize", f); }, [shown]);
  if (!shown || !v) return null;
  const aspect = v.w && v.h ? v.w / v.h : 16 / 9;
  const w = Math.max(200, Math.min(box.w, innerWidth - 32)), h = w / aspect + (w < 560 ? 52 : 26); // the title bar wraps to two lines when narrow
  const x = box.x < 0 ? innerWidth - w - 24 : Math.max(0, Math.min(box.x, innerWidth - w));
  const y = box.y < 0 ? 140 : Math.max(0, Math.min(box.y, innerHeight - h));
  const drag = (e: React.PointerEvent, resize: boolean) => {
    if (e.button !== 0 || (e.target as HTMLElement).closest("button")) return;
    e.preventDefault();
    const x0 = e.clientX, y0 = e.clientY, start = { x, y, w };
    let last = { ...start };
    const move = (ev: PointerEvent) => {
      last = resize ? { ...start, w: Math.max(200, start.w + ev.clientX - x0) } : { ...start, x: start.x + ev.clientX - x0, y: start.y + ev.clientY - y0 };
      setBox(last);
    };
    const up = () => { removeEventListener("pointermove", move); removeEventListener("pointerup", up); pic.setBox(last); };
    addEventListener("pointermove", move);
    addEventListener("pointerup", up);
  };
  return (
    <div id="picture-window" className="fixed z-30 bg-sheet rounded-[2px] shadow-[0_10px_30px_rgba(0,0,0,0.6),inset_0_0_0_1px_rgba(0,0,0,1)] flex flex-col"
      style={{ left: x, top: y, width: w }}>
      <div className="min-h-[26px] flex-none flex flex-wrap items-center gap-x-2 gap-y-1 px-2 py-[3px] text-[11px] cursor-grab active:cursor-grabbing" onPointerDown={(e) => drag(e, false)}>
        <span className="font-medium">Picture</span>
        <SyncChip />
        <span className="flex-1" />
        <span className="text-text2 whitespace-nowrap">Offset {pic.offset} frame{Math.abs(pic.offset) === 1 ? "" : "s"}</span>
        <Button className={cx(small, "bg-seg text-text")} onPress={() => void app.picture.edit.setOffset()}>Set Offset…</Button>
        <Button className={cx(small, "bg-seg text-text")} onPress={() => pic.setMode("dock")}>Dock</Button>
        <Button className={cx(small, "bg-seg text-text")} onPress={() => { pic.popOut(); }}>Pop Out</Button>
        <Button aria-label="Hide the picture window" className={cx(small, "bg-seg text-text")} onPress={() => pic.setMode("hidden")}>Hide</Button>
      </div>
      <div ref={host} className="relative bg-black" style={{ height: w / aspect }}>
        <span data-picture-tc className="absolute left-1/2 bottom-2 -translate-x-1/2 bg-black/65 px-2 text-white font-medium text-[15px] leading-[1.4] font-mono tabular-nums pointer-events-none" />
        <span aria-hidden className="absolute right-0 bottom-0 size-4 cursor-nwse-resize" onPointerDown={(e) => drag(e, true)} />
      </div>
    </div>
  );
}

/** The picture in the Detail View, right of the clip or track (Dock). */
export function PictureDock() {
  const app = useApp();
  const pic = app.picture.track, v = app.model.video();
  const shown = !!v && pic.state === "linked" && pic.mode === "dock";
  const host = useVideoHost(shown);
  if (!shown || !v) return null;
  const aspect = v.w && v.h ? v.w / v.h : 16 / 9;
  return (
    <div id="picture-dock" className="flex-none flex flex-col border-l border-line bg-black min-h-0" style={{ aspectRatio: `${aspect} / 1`, maxWidth: "45%" }}>
      <div className="min-h-bar flex-none flex flex-wrap items-center gap-x-2 gap-y-1 px-2 py-[3px] bg-head border-b border-line text-[11px]">
        <span className="font-medium">Picture</span>
        <SyncChip />
        <span className="flex-1" />
        <Button className={cx(small, "bg-seg text-text")} onPress={() => pic.setMode("float")}>Float</Button>
        <Button className={cx(small, "bg-seg text-text")} onPress={() => { pic.popOut(); }}>Pop Out</Button>
      </div>
      <div ref={host} className="relative flex-1 min-h-0">
        <span data-picture-tc className="absolute left-1/2 bottom-2 -translate-x-1/2 bg-black/65 px-2 text-white font-medium text-[13px] leading-[1.4] font-mono tabular-nums pointer-events-none" />
      </div>
    </div>
  );
}

/** Timecode and frame rate in the toolbar, with a picture in the project. */
export function ToolbarTimecode() {
  const app = useApp();
  const { model, canEdit } = app;
  if (!model.video()) return null;
  return (
    <>
      <span id="timecode" data-picture-tc data-info={`Timecode of the picture at the playhead. Go to Timecode: ${keyLabel("Alt+G")}`}
        className="lcd h-ctl flex items-center px-2.5 rounded-[7px] bg-lane shadow-[inset_0_0_0_1px_var(--color-seg)] text-yellow text-[15px] font-medium tabular-nums tracking-[0.4px] whitespace-nowrap" />
      <Select id="frame-rate" small label="Frame rate" value={rateId(model.videoRate())} isDisabled={!canEdit()} className="flex-none"
        options={RATES.map((r) => ({ id: r.id, label: r.label }))}
        onChange={(id) => { const r = RATES.find((x) => x.id === id); if (r) model.setVideoRate(r.rate); }} />
    </>
  );
}

/** Share the Picture with Collaborators? Asked once after Add Video, and from the track's menu. Nothing uploads before Share Copy. */
export function ShareSheet() {
  const app = useApp();
  const edit = app.picture.edit;
  useSignal(edit.sheet);
  const info = edit.shareInfo();
  return (
    <Sheet isOpen={!!info} onOpenChange={(o) => { if (!o) edit.closeShare(); }} id="share-picture" label="Share the picture with collaborators?" className="w-[min(470px,calc(100vw-32px))] px-5 pt-[18px] pb-4">
      {info && (
        <div className="flex flex-col gap-3">
          <h2 className="m-0 text-[13px] font-medium">Share the Picture with Collaborators?</h2>
          <div className="flex flex-col gap-0.5 bg-lane rounded-[2px] px-2.5 py-2 shadow-[inset_0_0_0_1px_var(--color-seg)]">
            <span className="text-[12px]">{info.name} · {info.size} · {info.rate}</span>
            <span className="text-text2 text-[11px]">Linked on this computer</span>
          </div>
          <p className="m-0 text-text2 text-[12px] leading-[1.45]">Togeda makes a {info.lines}p copy, about {info.copy} for this {info.length} video, and uploads it. Everyone in this project then sees the picture without finding the file. Your original stays on this computer.</p>
          <p className="m-0 text-text3 text-[11px] leading-[1.45]">You can change this later in the picture track's menu: Share Picture Copy, or Stop Sharing.</p>
          <div className="flex justify-end gap-2 mt-1">
            <Push id="share-later" onPress={() => edit.closeShare()}>Not Now</Push>
            <Push primary id="share-copy" onPress={() => edit.shareCopy()}>Share Copy</Push>
          </div>
        </div>
      )}
    </Sheet>
  );
}

/** Spot: puts the selected clip at a timecode, with the frame inside it that should land there (Pro Tools' sync point). */
export function SpotSheet() {
  const app = useApp();
  const edit = app.picture.edit;
  useSignal(edit.sheet);
  const info = edit.spotInfo();
  return (
    <Sheet isOpen={!!info} onOpenChange={(o) => { if (!o) edit.closeSpot(); }} id="spot" label="Spot clip" className="w-[min(420px,calc(100vw-32px))] px-5 pt-[18px] pb-4">
      {info && <SpotBody key={info.id} info={info} />}
    </Sheet>
  );
}
function SpotBody({ info }: { info: NonNullable<ReturnType<ReturnType<typeof useApp>["picture"]["edit"]["spotInfo"]>> }) {
  const edit = useApp().picture.edit;
  const [start, setStart] = useState(info.start);
  const [sync, setSync] = useState("00:00:00:00");
  const [error, setError] = useState("");
  const row = "grid grid-cols-[96px_1fr] items-center gap-2";
  return (
    <Form className="flex flex-col gap-3" onSubmit={(e) => { e.preventDefault(); setError(edit.spot(info.id, start, sync) ?? ""); }}>
      <h2 className="m-0 text-[13px] font-medium">Spot “{info.name}”</h2>
      <label className={row}><span className="text-text2 text-[12px]">Start</span>
        <input id="spot-start" autoFocus value={start} onChange={(e) => setStart(e.target.value)} onFocus={(e) => e.target.select()} className={cx(fieldClass, "tabular-nums")} /></label>
      <label className={row}><span className="text-text2 text-[12px]">Sync point</span>
        <input id="spot-sync" value={sync} onChange={(e) => setSync(e.target.value)} onFocus={(e) => e.target.select()} className={cx(fieldClass, "tabular-nums")} /></label>
      <p className="m-0 text-text2 text-[11px] leading-[1.45]">Type a timecode, or press Use Playhead. The sync point is how far into the clip the moment is that should land on the start, such as the door's impact rather than the clip's first sample.</p>
      {error && <p role="alert" className="m-0 text-red text-[12px]">{error}</p>}
      <div className="flex justify-end gap-2 mt-1">
        <Push id="spot-playhead" onPress={() => setStart(info.playhead)}>Use Playhead</Push>
        <Push data-cancel onPress={() => edit.closeSpot()}>Cancel</Push>
        <Push type="submit" primary id="spot-ok">Spot</Push>
      </div>
    </Form>
  );
}
