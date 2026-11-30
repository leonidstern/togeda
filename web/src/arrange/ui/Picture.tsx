// The picture track's panels (video design, sections A to C): its header
// row, the picture window (floating, docked in the Detail View, or in its own
// browser window), the toolbar's timecode and frame rate, the Spot sheet, and
// the Share the Picture sheet (section B).
// The frame loop in main.tsx writes the timecode ([data-picture-tc]), the
// song position under it ([data-picture-bars]), the sync chip
// ([data-picture-sync]) and the header's Sync box ([data-picture-sync-box])
// each frame, so React doesn't re-render them. The Conform sheet lists what
// changed between two cuts (pictureEdit.ts, conform.ts).

import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { Button, Form, ToggleButton } from "react-aria-components";
import { cx, fieldClass, popPanel, Push, Select, Sheet } from "../../ui/kit";
import { useSignal } from "../../ui/store";
import type { Row } from "../canvas";
import { keyLabel } from "../keys";
import { framesToTc, RATES, rateId, rateLabel } from "../timecode";
import { OVERLAY_SIZE, type WindowBox } from "../video";
import { SIZE } from "../../ui/sizes";
import { Icon } from "../../ui/Icon";
import { useApp } from "./ctx";
import { REVIEW } from "../../review/data";
import { HeightGrip } from "./Headers";
import { ScrubField } from "./ScrubField";
import { PinButton, PicturePins } from "./PicturePins";

const th = "th absolute inset-x-0 flex border-b overflow-hidden";
const strip = "strip w-1 my-1.5 ml-1 rounded-1 flex-none";
const small = "h-ctl-xs px-1.5 rounded-1 border-0 text-xs font-medium whitespace-nowrap flex-none";

/** "In Sync", "Out of Sync by 2 Frames": written by the frame loop; the dot follows data-state. */
function SyncChip({ className }: { className?: string }) {
  return (
    <span className={cx("chip inline-flex items-center gap-1 h-ctl-xs px-[7px] rounded-1 bg-lane text-micro whitespace-nowrap",
      "before:content-[''] before:size-2 before:rounded-full before:bg-green data-[state=off]:before:bg-orange data-[state=off]:shadow-[0_0_0_1px_var(--color-orange)] data-[state=none]:before:bg-text3",
      className)} data-picture-sync data-state="in">In Sync</span>
  );
}

/** A line under the header's name, as a track's inserts (Inserts.tsx): 18 px, one thing per line. */
const line = "min-h-[18px] flex-none flex items-center gap-1 px-1.5 rounded-1 text-xs min-w-0";
const lineBtn = cx(line, "border-0 text-left bg-lane text-text [overflow-wrap:anywhere] data-[pressed]:bg-seg");
const addLine = cx(line, "border-0 text-left bg-transparent text-text3 shadow-[inset_0_0_0_1px_var(--color-lane)] whitespace-nowrap data-[pressed]:bg-lane disabled:opacity-60");
const dim = "min-h-[18px] flex-none flex items-center text-text2 text-micro leading-[13px]";
const toggle = "h-ctl-xs rounded-1 border-0 bg-seg text-text text-xs font-medium data-selected:bg-accent data-selected:text-white disabled:opacity-60";
const box = "h-ctl-xs w-10 rounded-1 border-0 bg-lane text-text text-xs text-center tabular-nums outline-none shadow-[inset_0_0_0_1px_var(--color-seg)] focus:shadow-[inset_0_0_0_1px_rgba(255,255,255,0.3)]";
const fmtOffset = (n: number) => `${n > 0 ? "+" : n < 0 ? "−" : "+"}${Math.abs(n)} f`;
const parseOffset = (t: string) => { const n = Number(t.replace(/f(rames?)?/i, "").replace("−", "-").replace(",", ".").trim()); return Number.isFinite(n) ? n : null; };

/**
 * The picture track's header, laid out as a track's (Leo 2026-10-28): the
 * name with the cut playing (v12 ▾), then one line each for the file, its
 * rate and size, where it starts, what's needed when it isn't linked here and
 * + Guide audio; on the right Show and Lock over this person's offset and the
 * Sync box, where a track has its number and S over volume and pan.
 */
export function PictureRow({ r }: { r: Row }) {
  const app = useApp();
  const { model, act, canEdit } = app;
  const { track: pic, edit } = app.picture;
  const v = model.video();
  if (!v) return null;
  const at = (e: { target: EventTarget }) => (e.target as HTMLElement).getBoundingClientRect();
  const menu = (x: number, y: number, keyboard = false) => act.openMenu(x, y, edit.menu(), keyboard);
  const asks = edit.asking(), me = edit.me(), copy = model.videoCopy(), lock = model.videoLocked(), ro = !canEdit();
  const cut = edit.versions().find((x) => x.playing);
  const shownCopy = pic.source === "copy" ? copy : null;
  const guide = model.videoGuide(), pops = edit.popInfo(), comparing = edit.comparing();
  const status = (() => {
    if (pic.sharing) {
      const s = pic.sharing;
      return <span className={dim} data-picture-sharing={s.step}>{s.step === "making" ? `Making the shared copy ${Math.round(s.done * 100)}%`
        : s.step === "uploading" ? `Uploading the shared copy ${Math.round(s.done * 100)}%` : "Checking the shared copy…"}</span>;
    }
    if (asks.length) return <>
      <span className={cx(dim, "!text-text")} data-picture-asks>{asks.map((u) => edit.nameOf(u)).join(", ")} asked for it</span>
      <span className="flex-none flex gap-1">
        <Push small primary id="picture-share-asked" onPress={() => edit.openShare()}>Share…</Push>
        <Push small id="picture-asks-later" onPress={() => edit.notNowToAsks()}>Not Now</Push>
      </span>
    </>;
    if (pic.state === "linked") return <>
      {pic.cutsDone !== null ? <span className={dim} data-picture-cuts>Finding cuts {Math.round(pic.cutsDone * 100)}%</span>
        : pic.guiding !== null ? <span className={dim} data-picture-guiding>Reading the sound {Math.round(pic.guiding * 100)}%</span>
        : <span className={dim} data-picture-start>Starts {framesToTc(v.tc, model.videoRate())}</span>}
      {pic.source === "copy" && !REVIEW && <Button id="picture-link-original" className={lineBtn} onPress={() => void edit.link()}>Link Your Original…</Button>}
    </>;
    if (pic.fetching !== null) return <span className={dim} data-picture-fetching>Downloading the picture {Math.round(pic.fetching * 100)}%</span>;
    if (pic.state === "permission") return <Push small primary id="picture-allow" onPress={() => void pic.allow()} className="self-start">Allow Access</Push>;
    if (!copy && v.by !== me && !ro) return <>
      {model.videoAsks().includes(me)
        ? <span className={dim} data-picture-asked>Asked {edit.nameOf(v.by)}</span>
        : <Push small primary id="picture-ask" className="self-start" onPress={() => edit.askToShare()}>Ask {edit.nameOf(v.by)} to Share</Push>}
      <Button id="picture-link" className={lineBtn} onPress={() => void edit.link()}>Link Video…</Button>
    </>;
    return <>
      <span className={dim}>{ro ? "Not on this computer" : "Not on this computer yet"}</span>
      <Push small primary id="picture-link" className="self-start" onPress={() => void edit.link()}>Link Video…</Push>
    </>;
  })();
  return (
    <div className={cx(th, "picture bg-side border-line select-none")} style={{ top: r.y, height: r.h }} data-picture-row
      onContextMenu={(e) => { e.preventDefault(); if (!REVIEW) menu(e.clientX, e.clientY); }}>
      <div className={strip} style={{ background: "var(--color-text)" }} />
      <div className="body flex-1 min-w-0 pl-2 pr-1 pt-1 pb-0.5 flex flex-col gap-0.5 overflow-hidden">
        <div className="h-ctl-xs flex-none flex items-center gap-1.5 min-w-0">
          <span className="name text-sm font-medium whitespace-nowrap">Picture</span>
          {!REVIEW && <Button id="picture-version" aria-label={`Cut of the picture: ${cut?.label ?? ""}`} data-info="The cut playing. Earlier cuts stay here with their cut marks."
            className="h-4 flex items-center gap-0.5 pl-1.5 pr-0.5 rounded-1 border-0 bg-ctl text-text text-micro whitespace-nowrap data-[pressed]:bg-seg"
            onPress={(e) => { const b = at(e); act.openMenu(b.left, b.bottom + 4, edit.versionItems(), e.pointerType === "keyboard"); }}>
            {cut?.label}<Icon name="chevron" className="size-3" />
          </Button>}
        </div>
        {REVIEW ? <span className={dim} data-picture-name>The picture as sent</span> : <Button id="picture-menu" aria-label={`${v.name}: picture track menu`} className={lineBtn} data-picture-name
          onPress={(e) => { const b = at(e); menu(b.left, b.bottom + 4, e.pointerType === "keyboard"); }}>
          {shownCopy ? `${shownCopy.h}p copy from ${edit.nameOf(shownCopy.by)}` : v.name}
        </Button>}
        <span className={dim} data-picture-info>{rateLabel(model.videoRate())} · {shownCopy ? `${shownCopy.w}×${shownCopy.h}` : `${v.w}×${v.h}`}</span>
        {status}
        {comparing && <span className={dim} data-picture-comparing>Comparing with {comparing}{pic.reading !== null ? `: reading frames ${Math.round(pic.reading * 100)}%` : "…"}</span>}
        {pic.lastPass && <Button id="picture-pass" className={cx(lineBtn, "!text-orange")} data-info="Frames the picture dropped or fell behind in the last play. Click to go where it started."
          onPress={() => edit.goToPass()}>{pic.passText(true)}</Button>}
        {pops && <Button id="picture-pops" className={cx(lineBtn, !pops.ok && "!text-orange")} data-picture-pops={pops.ok ? "ok" : "off"}
          data-info="The head pop against the picture's 2-pop flash. Click to check again." onPress={() => void edit.checkPops()}>{pops.text}</Button>}
        {!ro && (pic.state === "linked" || guide) && (guide
          ? <span className={dim} data-picture-guide>Guide: {model.track(guide)?.name}</span>
          : <Button id="picture-guide" className={addLine} isDisabled={pic.guiding !== null}
            data-info="The video's own sound as a track, lined up with the picture" onPress={() => void edit.addGuide()}>+ Guide Audio</Button>)}
      </div>
      <div className="ctl flex-none grid grid-cols-[40px_40px] auto-rows-[18px] gap-x-1 gap-y-0.5 pt-1 pr-1.5 content-start">
        <ToggleButton id="picture-window-toggle" className={toggle} isSelected={pic.state === "linked" && pic.mode !== "hidden"} isDisabled={pic.state !== "linked"}
          data-info={`The picture window (${keyLabel("Alt+V")})`}
          onChange={() => (pic.mode === "popout" ? pic.setMode("float") : edit.toggleWindow())}>Show</ToggleButton>
        {!REVIEW && <ToggleButton id="picture-lock" className={toggle} isSelected={lock} isDisabled={ro}
          data-info={lock ? "Locked for everyone: Spot Video, Frame Rate, new cuts and removing the track wait until it's unlocked" : "Lock the picture for everyone, so it can't be moved or re-timed by mistake"}
          onChange={() => edit.toggleLock()}>Lock</ToggleButton>}
        <ScrubField id="picture-offset" label="Picture offset for you" value={pic.offset} reset={0} digits={0} min={-1000} max={1000} step={1} fine={1} dragStep={1}
          info={`Your picture offset: ${fmtOffset(pic.offset)}rames. Positive shows the picture later, for a screen that runs early. Only for you.`}
          format={fmtOffset} parse={parseOffset} className={box} onSet={(n) => pic.setOffset(n)} />
        <span className={cx("h-ctl-xs grid place-items-center rounded-1 bg-seg text-text text-xs font-medium tabular-nums whitespace-nowrap",
          "data-[state=off]:bg-red data-[state=off]:text-white data-[state=none]:text-text3")} data-picture-sync-box data-state="in"
          data-info="Sync: red with the frames when the picture falls behind (−) or runs ahead (+) of the sound">Sync</span>
      </div>
      <HeightGrip id="picture" h={r.h} reset={SIZE.picture} />
    </div>
  );
}

/** Puts the picture's <video> element in this box while it is shown. */
function useVideoHost(on: boolean) {
  const { picture } = useApp();
  const host = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    const el = picture.track.view();
    if (on && host.current && el.parentElement !== host.current) host.current.prepend(el);
  });
  return host;
}

/**
 * The last play's dropped frames or sync slip, on the picture at the edge away from the timecode overlay, so
 * the picture never moves for it (Leo 2026-11-30). A click goes where it started; the next play clears it.
 */
function PassLine() {
  const app = useApp();
  useSignal(app.ui);
  const pic = app.picture.track;
  if (!pic.lastPass) return null;
  return (
    <Button data-picture-pass className={cx("absolute left-1 right-1 z-[1] w-fit max-w-[calc(100%-8px)] px-1 rounded-1 border-0 bg-black/70 text-orange text-xs leading-[1.4] text-left whitespace-normal",
      pic.overlay.on && pic.overlay.top ? "bottom-1" : "top-1")}
      data-info="Frames the picture dropped or fell behind in the last play. Click to go where it started." onPress={() => app.picture.edit.goToPass()}>
      {pic.passText()}
    </Button>
  );
}

/**
 * The timecode over the picture, as this person set it (Timecode Overlay in
 * the picture window's menu): top or bottom, three sizes in parts of the
 * picture's height, a box from none to black, the song position under it.
 */
function TcOverlay() {
  const app = useApp();
  useSignal(app.ui);
  const o = app.picture.track.overlay;
  return (
    <div data-picture-overlay className={cx("absolute left-1/2 -translate-x-1/2 flex flex-col items-center px-[0.5em] text-white font-medium leading-[1.3] font-mono tabular-nums whitespace-nowrap pointer-events-none",
      o.top ? "top-[2cqh]" : "bottom-[2cqh]", !o.on && "hidden")}
      style={{ fontSize: `max(11px, ${OVERLAY_SIZE[o.size]}cqh)`, background: `rgb(0 0 0 / ${o.box}%)`, textShadow: o.box ? undefined : "0 0 3px #000, 0 0 1px #000" }}>
      <span data-picture-tc />
      {/* Always there, so the frame loop can fill it as soon as it's turned on. */}
      <span data-picture-bars className={cx("text-[0.6em] opacity-85", !o.bars && "hidden")} />
    </div>
  );
}
/** The picture's menu on a right-click: sizes, full screen, pop out, on top, overlay. */
function useWindowMenu() {
  const app = useApp();
  return (e: React.MouseEvent) => {
    e.preventDefault(); e.stopPropagation();
    // Where on the picture (0 to 1), for Add Comment Here… and Ask Agent Here… on that spot.
    const v = app.model.video(), r = (e.currentTarget as HTMLElement).getBoundingClientRect(), aspect = v?.w && v.h ? v.w / v.h : 16 / 9;
    const w = Math.min(r.width, r.height * aspect), h = w / aspect, x = (e.clientX - r.left - (r.width - w) / 2) / w, y = (e.clientY - r.top - (r.height - h) / 2) / h;
    const spot = x >= 0 && x <= 1 && y >= 0 && y <= 1 ? { k: "spot" as const, x: Math.round(x * 1e4) / 1e4, y: Math.round(y * 1e4) / 1e4, w: 0, h: 0 } : undefined;
    app.act.openMenu(e.clientX, e.clientY, app.picture.edit.windowItems(spot));
  };
}
/** The Window ▾ button in the picture's title bar: the same menu. */
function WindowMenuButton() {
  const app = useApp();
  return (
    <Button id="picture-window-menu" className={cx(small, "bg-seg text-text flex items-center gap-0.5 pr-0.5")} data-info="Sizes, Full Screen, Pop Out, Keep on Top and the timecode overlay (also on a right-click on the picture)"
      onPress={(e) => { const b = (e.target as HTMLElement).getBoundingClientRect(); app.act.openMenu(b.left, b.bottom + 4, app.picture.edit.windowItems(), e.pointerType === "keyboard"); }}>
      Window<Icon name="chevron" className="size-3" />
    </Button>
  );
}

/** Where a drag on the picture window's frame sizes it from: an edge or a corner (n = top, w = left). */
type Edge = "n" | "s" | "e" | "w" | "ne" | "nw" | "se" | "sw";
const EDGES: { e: Edge; cls: string }[] = [
  { e: "n", cls: "inset-x-3 -top-1 h-2 cursor-ns-resize" }, { e: "s", cls: "inset-x-3 -bottom-1 h-2 cursor-ns-resize" },
  { e: "w", cls: "inset-y-3 -left-1 w-2 cursor-ew-resize" }, { e: "e", cls: "inset-y-3 -right-1 w-2 cursor-ew-resize" },
  { e: "nw", cls: "-left-1 -top-1 size-3 cursor-nwse-resize" }, { e: "se", cls: "-right-1 -bottom-1 size-3 cursor-nwse-resize" },
  { e: "ne", cls: "-right-1 -top-1 size-3 cursor-nesw-resize" }, { e: "sw", cls: "-left-1 -bottom-1 size-3 cursor-nesw-resize" },
];
/** The window's title bar: one line, two when narrow (it wraps). */
const barH = (w: number) => (w < 560 ? 52 : 26);

/**
 * The picture over the timeline: drag its title bar to move it, any edge or
 * corner to size it (Leo 2026-11-29, "drag as enlarge this window with
 * picture"; it was one hidden corner). The picture keeps its shape, the
 * window stays on screen, and a double-click on the title bar fills the
 * screen and goes back, as a Mac window zooms.
 */
export function PictureWindow() {
  const app = useApp();
  useSignal(app.ui);
  const { model } = app;
  const pic = app.picture.track;
  const v = model.video();
  const shown = !!v && pic.state === "linked" && pic.mode === "float";
  const host = useVideoHost(shown);
  const onMenu = useWindowMenu();
  // While dragging, the box here; otherwise the saved one, which the menu's sizes set.
  const [dragBox, setDrag] = useState<WindowBox | null>(null);
  const [, setSize] = useState(0);
  // The box before a double-click filled the screen, to go back to.
  const before = useRef<WindowBox | null>(null);
  useEffect(() => { if (!shown) return; const f = () => setSize((n) => n + 1); addEventListener("resize", f); return () => removeEventListener("resize", f); }, [shown]);
  const box = dragBox ?? pic.box;
  if (!shown || !v) return null;
  const aspect = v.w && v.h ? v.w / v.h : 16 / 9;
  // As wide as fits: the screen's width, and its height with the title bar.
  // The wide title bar (26 px) only when the width it allows is 560 or more, after the screen's width.
  // The dropped-frames line sits on the picture (PassLine), so it never moves or shrinks it.
  const bar = barH;
  // Its room: under the toolbar and left of the comments or history panel (300 px) when it's open, so the
  // window never covers the Comment buttons or the comment being written (it did, PR 378's test round).
  // Filling the screen (a title-bar double-click) takes the whole window.
  const zoomed = !!before.current;
  const side = app.collab()?.panel && innerWidth >= 700 ? 300 : 0;
  const top = zoomed ? 0 : Math.max(0, Math.round(document.getElementById("toolbar")?.getBoundingClientRect().bottom ?? 0));
  const roomW = zoomed ? innerWidth : Math.max(1, innerWidth - side), roomH = innerHeight - top;
  // As wide as fits: the room's width, and its height with the title bar.
  // The wide title bar (26 px) only when the width it allows is 560 or more, after the room's width.
  const maxIn = (W: number, H: number) => {
    const wide = Math.min(W, (H - 26) * aspect);
    return Math.max(1, wide >= 560 ? wide : Math.min(W, (H - 52) * aspect, 559));
  };
  const maxW = maxIn(roomW, roomH);
  // At least 200 px wide, unless the room can't fit that (a tall picture in a short window).
  const fit = (w: number) => Math.max(Math.min(200, maxW), Math.min(w, maxW));
  const w = fit(box.w), h = w / aspect + bar(w);
  // At first at the room's right edge, clear of the panel.
  const x = box.x < 0 ? Math.max(0, roomW - w - 24) : Math.max(0, Math.min(box.x, roomW - w));
  const y = Math.max(top, box.y < 0 ? 140 : Math.min(box.y, innerHeight - h));
  const drag = (e: React.PointerEvent, edge: Edge | null) => {
    if (e.button !== 0 || (e.target as HTMLElement).closest("button")) return;
    e.preventDefault();
    e.stopPropagation();
    const x0 = e.clientX, y0 = e.clientY, start = { x, y, w }, startH = h;
    let last = { ...start }, moved = false;
    const move = (ev: PointerEvent) => {
      const dx = ev.clientX - x0, dy = ev.clientY - y0;
      if (!moved && Math.abs(dx) + Math.abs(dy) < 3) return; // a click (or a double-click's first) moves nothing
      moved = true;
      if (!edge) { last = { ...start, x: start.x + dx, y: start.y + dy }; setDrag(last); return; }
      // How much wider: from the side dragged, and for a corner whichever pulls further.
      const byX = edge.includes("e") ? dx : edge.includes("w") ? -dx : null;
      const byY = edge.includes("s") ? dy * aspect : edge.includes("n") ? -dy * aspect : null;
      const grow = byX === null ? byY! : byY === null ? byX : Math.abs(byX) > Math.abs(byY) ? byX : byY;
      const nw = fit(start.w + grow), nh = nw / aspect + bar(nw);
      // The opposite edge stays where it was.
      last = { w: nw, x: edge.includes("w") ? start.x + start.w - nw : start.x, y: edge.includes("n") ? start.y + startH - nh : start.y };
      setDrag(last);
    };
    const up = () => {
      removeEventListener("pointermove", move); removeEventListener("pointerup", up);
      if (!moved) return;
      before.current = null; // moved or sized by hand: a double-click fills the screen again
      pic.setBox(last); setDrag(null);
    };
    addEventListener("pointermove", move);
    addEventListener("pointerup", up);
  };
  const zoom = (e: React.MouseEvent) => {
    if ((e.target as HTMLElement).closest("button")) return;
    if (before.current) { pic.setBox(before.current, true); before.current = null; return; }
    before.current = { x, y, w };
    const fw = maxIn(innerWidth, innerHeight), fh = fw / aspect + bar(fw);
    pic.setBox({ w: fw, x: Math.round((innerWidth - fw) / 2), y: Math.max(0, Math.round((innerHeight - fh) / 2)) }, true);
  };
  return (
    <div id="picture-window" className={cx("fixed z-30 flex flex-col", popPanel)}
      style={{ left: x, top: y, width: w }}>
      <div className="min-h-[26px] flex-none flex flex-wrap items-center gap-x-2 gap-y-1 px-2 py-[3px] text-xs cursor-grab active:cursor-grabbing" onPointerDown={(e) => drag(e, null)} onDoubleClick={zoom}
        data-info="Picture window: drag here to move it, any edge or corner to size it; double-click to fill the screen and back">
        <span className="font-medium">Picture</span>
        <SyncChip />
        <span className="flex-1" />
        <span className="text-text2 whitespace-nowrap">Offset {pic.offset} frame{Math.abs(pic.offset) === 1 ? "" : "s"}</span>
        {!REVIEW && <Button className={cx(small, "bg-seg text-text")} onPress={() => void app.picture.edit.setOffset()}>Set Offset…</Button>}
        <PinButton />
        {!REVIEW && <Button className={cx(small, "bg-seg text-text")} onPress={() => pic.setMode("dock")}>Dock</Button>}
        <WindowMenuButton />
        <Button aria-label="Hide the picture window" className={cx(small, "bg-seg text-text")} onPress={() => pic.setMode("hidden")}>Hide</Button>
      </div>
      <div ref={host} data-picture-host onContextMenu={onMenu} className="relative bg-black [container-type:size]" style={{ height: w / aspect }}>
        <span data-picture-outside className="absolute inset-x-2 top-1/2 -translate-y-1/2 text-center text-white font-medium text-base leading-[1.4] pointer-events-none" />
        <TcOverlay />
        <PassLine />
        <PicturePins />
        {/* A 1 px mark in the corner says it sizes; every edge and corner does. */}
        <span aria-hidden className="absolute right-[3px] bottom-[3px] size-2 border-r border-b border-white/50 pointer-events-none" />
      </div>
      {EDGES.map(({ e, cls }) => <span key={e} aria-hidden data-picture-edge={e} className={cx("absolute z-10", cls)} onPointerDown={(ev) => drag(ev, e)} />)}
    </div>
  );
}

/** The picture in the Detail View, right of the clip or track (Dock). */
export function PictureDock() {
  const app = useApp();
  const pic = app.picture.track, v = app.model.video();
  const shown = !!v && pic.state === "linked" && pic.mode === "dock";
  const host = useVideoHost(shown);
  const onMenu = useWindowMenu();
  if (!shown || !v) return null;
  const aspect = v.w && v.h ? v.w / v.h : 16 / 9;
  return (
    <div id="picture-dock" className="flex-none flex flex-col border-l border-line bg-black min-h-0" style={{ aspectRatio: `${aspect} / 1`, maxWidth: "45%" }}>
      <div className="min-h-bar flex-none flex flex-wrap items-center gap-x-2 gap-y-1 px-2 py-[3px] bg-panel border-b border-line text-xs">
        <span className="font-medium">Picture</span>
        <SyncChip />
        <span className="flex-1" />
        <PinButton />
        <Button className={cx(small, "bg-seg text-text")} onPress={() => pic.setMode("float")}>Float</Button>
        <WindowMenuButton />
      </div>
      <div ref={host} data-picture-host onContextMenu={onMenu} className="relative flex-1 min-h-0 [container-type:size]">
        <span data-picture-outside className="absolute inset-x-2 top-1/2 -translate-y-1/2 text-center text-white font-medium text-base leading-[1.4] pointer-events-none" />
        <TcOverlay />
        <PassLine />
        <PicturePins />
      </div>
    </div>
  );
}

/** Timecode and frame rate in the toolbar, with a picture in the project. */
export function ToolbarTimecode() {
  const app = useApp();
  const { model } = app;
  if (!model.video()) return null;
  return (
    <>
      <span id="timecode" data-picture-tc data-info={`Timecode of the picture at the playhead. Go to Timecode: ${keyLabel("Alt+G")}`}
        className="lcd h-ctl flex items-center px-2.5 rounded-2 bg-lane shadow-[inset_0_0_0_1px_var(--color-seg)] text-yellow text-title font-medium tabular-nums tracking-[0.4px] whitespace-nowrap" />
    </>
  );
}

/** The picture's frame rate, on the right of the toolbar (film projects only). */
export function ToolbarFrameRate() {
  const app = useApp();
  const { model, canEdit } = app;
  if (!model.video()) return null;
  return (
    <>
      <Select id="frame-rate" small label="Frame rate" value={rateId(model.videoRate())} isDisabled={!canEdit() || model.videoLocked()} className="flex-none"
        options={RATES.map((r) => ({ id: r.id, label: r.label }))}
        onChange={(id) => { const r = RATES.find((x) => x.id === id); if (r) app.picture.edit.setRate(r.rate); }} />
    </>
  );
}

/** Share the Picture with Collaborators? From the track's menu, or Share… when someone asked. Nothing uploads before Share Copy. */
export function ShareSheet() {
  const app = useApp();
  const edit = app.picture.edit;
  useSignal(edit.sheet);
  const info = edit.shareInfo();
  return (
    <Sheet isOpen={!!info} onOpenChange={(o) => { if (!o) edit.closeShare(); }} id="share-picture" label="Share the picture with collaborators?" className="w-[min(470px,calc(100vw-32px))] px-5 pt-[18px] pb-4">
      {info && (
        <div className="flex flex-col gap-3">
          <h2 className="m-0 text-title font-medium">Share the Picture with Collaborators?</h2>
          <div className="flex flex-col gap-0.5 bg-lane rounded-2 px-2.5 py-2 shadow-[inset_0_0_0_1px_var(--color-seg)]">
            <span className="text-sm">{info.name} · {info.size} · {info.rate}</span>
            <span className="text-text2 text-xs">Linked on this computer</span>
          </div>
          <p className="m-0 text-text2 text-sm leading-[1.45]">Togeda makes a {info.lines}p copy, about {info.copy} for this {info.length} video, and uploads it. Everyone in this project then sees the picture without finding the file. Your original stays on this computer.</p>
          <p className="m-0 text-text3 text-xs leading-[1.45]">You can change this later in the picture track's menu: Share Picture Copy, or Stop Sharing.</p>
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
    <Sheet isOpen={!!info} onOpenChange={(o) => { if (!o) edit.closeSpot(); }} id="spot" label="Spot clip" className="w-[min(480px,calc(100vw-32px))] px-5 pt-[18px] pb-4">
      {info && <SpotBody key={info.id} info={info} />}
    </Sheet>
  );
}
function SpotBody({ info }: { info: NonNullable<ReturnType<ReturnType<typeof useApp>["picture"]["edit"]["spotInfo"]>> }) {
  const edit = useApp().picture.edit;
  const [start, setStart] = useState(info.start);
  const [sync, setSync] = useState("00:00:00:00");
  const [error, setError] = useState("");
  const row = "grid grid-cols-[96px_1fr_auto] items-center gap-2";
  return (
    <Form className="flex flex-col gap-3" onSubmit={(e) => { e.preventDefault(); setError(edit.spot(info.id, start, sync) ?? ""); }}>
      <h2 className="m-0 text-title font-medium">Spot “{info.name}”</h2>
      <label className={row}><span className="text-text2 text-sm">Start</span>
        <input id="spot-start" autoFocus value={start} onChange={(e) => setStart(e.target.value)} onFocus={(e) => e.target.select()} className={cx(fieldClass, "tabular-nums")} />
        <Push small id="spot-playhead" onPress={() => setStart(info.playhead)}>Use Playhead</Push></label>
      <label className={row}><span className="text-text2 text-sm">Sync point</span>
        <input id="spot-sync" value={sync} onChange={(e) => setSync(e.target.value)} onFocus={(e) => e.target.select()} className={cx(fieldClass, "tabular-nums")} />
        <Push small id="spot-sync-playhead" isDisabled={!info.syncAtPlayhead} onPress={() => info.syncAtPlayhead && setSync(info.syncAtPlayhead)}>Use Playhead</Push></label>
      <p className="m-0 text-text2 text-xs leading-[1.45]">Type a timecode, or press Use Playhead. The sync point is how far into the clip the moment is that should land on the start, such as the door's impact rather than the clip's first sample. Put the playhead on that moment in the clip and press its Use Playhead to set it to the sample, or type frames with hundredths (00:00:00:12.40) or milliseconds (520 ms).</p>
      {error && <p role="alert" className="m-0 text-red text-sm">{error}</p>}
      <div className="flex justify-end gap-2 mt-1">
        <Push data-cancel onPress={() => edit.closeSpot()}>Cancel</Push>
        <Push type="submit" primary id="spot-ok">Spot</Push>
      </div>
    </Form>
  );
}

/**
 * Conform: after a new cut (or Compare with Earlier Cut…), what changed from
 * the cut before, shot by shot, and one button that moves the session to
 * match (Pro Tools users do this with an EDL and a conform tool).
 */
export function ConformSheet() {
  const app = useApp();
  const edit = app.picture.edit;
  useSignal(edit.sheet);
  const info = edit.conformInfo();
  return (
    <Sheet isOpen={!!info} onOpenChange={(o) => { if (!o) edit.closeConform(); }} id="conform" label="Conform to the new cut" className="w-[min(520px,calc(100vw-32px))] px-5 pt-[18px] pb-4">
      {info && (
        <div className="flex flex-col gap-3">
          <h2 className="m-0 text-title font-medium">Conform to {info.to}?</h2>
          <p className="m-0 text-text2 text-sm">What changed from {info.from}, frame by frame:</p>
          <ul id="conform-changes" className="m-0 p-0 list-none flex flex-col gap-1 max-h-[45vh] overflow-y-auto bg-lane rounded-2 px-2.5 py-2 shadow-[inset_0_0_0_1px_var(--color-seg)]">
            {info.changes.map((c, i) => <li key={i} className="text-sm leading-[1.4] tabular-nums" data-kind={c.kind}>{c.text}</li>)}
          </ul>
          <p className="m-0 text-text2 text-sm leading-[1.45]">Conform moves every clip, automation point, section and comment with the picture it was on. Taken-out picture takes its sound with it, new picture gets silence, and moved shots take theirs along. One Undo puts everything back.</p>
          <div className="flex justify-end gap-2 mt-1">
            <Push id="conform-later" onPress={() => edit.closeConform()}>Not Now</Push>
            <Push primary id="conform-ok" isDisabled={!app.canEdit()} onPress={() => edit.conformNow()}>Conform</Push>
          </div>
        </div>
      )}
    </Sheet>
  );
}
