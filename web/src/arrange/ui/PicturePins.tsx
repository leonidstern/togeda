// Pins on the picture (Leo 2026-11-29, "pins like from labit on top of them if
// user want to give feedback there", recs 1-4 of the picture pins page): a
// comment can point at a spot in a frame, a point or a box, kept as parts of
// the picture (collab.ts Piece "spot") so it sits on the same place at any
// window size. Pin (the picture window's title bar) places one: click a point
// or drag a box, and the New Comment box opens on it. A pin shows on its frame
// and, while its comment is open, faded through the rest of its shot (cut
// mark to cut mark); while playing only as a small dot. A click opens its
// thread and, while stopped, goes to its frame; your own pins (any,
// for an editor) drag to move, a box's edges and corners to size it.

import { useEffect, useRef, useState } from "react";
import { Button } from "react-aria-components";
import { cx } from "../../ui/kit";
import { useSignal } from "../../ui/store";
import type { Spot2D, Thread } from "../collab";
import { useApp } from "./ctx";

const small = "h-ctl-xs px-1.5 rounded-1 border-0 text-xs font-medium whitespace-nowrap flex-none";
/** Under this many pixels a drag is a click: a point, not a box. */
const CLICK_PX = 5;
const clamp = (v: number) => Math.max(0, Math.min(1, v));
const round = (v: number) => Math.round(clamp(v) * 10000) / 10000;

/** Pin in the picture's title bar: the next click or drag on the picture places a pin. */
export function PinButton() {
  const app = useApp();
  useSignal(app.ui);
  const c = app.collab(), pic = app.picture.track;
  if (!c?.canComment()) return null;
  return (
    <Button id="picture-pin" data-pressed-on={pic.pinning || undefined}
      className={cx(small, pic.pinning ? "bg-accent text-white" : "bg-seg text-text")}
      data-info={pic.pinning ? "Pin: click a spot on the picture, or drag a box over it, then write your comment · Esc cancels" : "Pin: comment on a spot in this frame (a face, a logo): click it or drag a box over it"}
      onPress={() => pic.setPinning(!pic.pinning)}>Pin</Button>
  );
}

/** Where the picture is drawn inside its host: the video keeps its shape (object-contain), so there can be bars. */
function contentBox(host: DOMRect, aspect: number) {
  const w = Math.min(host.width, host.height * aspect), h = w / aspect;
  return { x: (host.width - w) / 2, y: (host.height - h) / 2, w, h };
}

type Drag = { id: string | null; mode: "new" | "move" | "click" | "n" | "s" | "e" | "w" | "ne" | "nw" | "se" | "sw"; x0: number; y0: number; start: Spot2D; now: Spot2D; moved: boolean };

/** The pins over one picture host (the floating window or the dock). */
export function PicturePins() {
  const app = useApp();
  useSignal(app.ui);
  const c = app.collab(), pic = app.picture.track, edit = app.picture.edit, model = app.model;
  const layer = useRef<HTMLDivElement>(null);
  const [size, setSize] = useState({ width: 0, height: 0 });
  // The frame shown and whether it plays, read each animation frame; React renders only when they change.
  const [at, setAt] = useState({ frame: 0, shot: 0, playing: false });
  const [drag, setDrag] = useState<Drag | null>(null);
  const dragRef = useRef<Drag | null>(null);
  dragRef.current = drag;

  useEffect(() => {
    const el = layer.current?.parentElement;
    if (!el) return;
    const ro = new ResizeObserver(() => { const r = el.getBoundingClientRect(); setSize({ width: r.width, height: r.height }); });
    ro.observe(el);
    return () => ro.disconnect();
  }, []);
  useEffect(() => {
    let raf = 0;
    const tick = () => {
      raf = requestAnimationFrame(tick);
      const t = edit.secOf(app.playhead()), frame = pic.frame(t), shot = shotOf(t), playing = pic.playing;
      setAt((o) => (o.frame === frame && o.shot === shot && o.playing === playing ? o : { frame, shot, playing }));
    };
    tick();
    return () => cancelAnimationFrame(raf);
  // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);
  useEffect(() => {
    if (!pic.pinning) return;
    const esc = (e: KeyboardEvent) => { if (e.key === "Escape") { e.stopPropagation(); pic.setPinning(false); } };
    addEventListener("keydown", esc, true);
    return () => removeEventListener("keydown", esc, true);
  }, [pic, pic.pinning]);

  /** Which shot a song time is in: the cuts before it, in seconds of the video. */
  function shotOf(t: number): number {
    const vs = t - model.videoAt();
    let n = 0;
    for (const x of model.videoCuts()) if (x <= vs) n++;
    return n;
  }

  const v = model.video();
  if (!c || !v) return <div ref={layer} hidden />;
  const aspect = v.w && v.h ? v.w / v.h : 16 / 9;
  const box = contentBox({ width: size.width, height: size.height } as DOMRect, aspect);
  const tOf = (tick: number) => edit.secOf(tick);

  // The pins to show: open comments with a spot in this shot, the open thread even when resolved, and the draft's.
  type Shown = { id: string | null; n: number; spot: Spot2D; on: boolean; open: boolean; t?: Thread };
  const list: Shown[] = [];
  // Numbered as in the Comments panel and on the ruler.
  const all = c.threads(), n = all.length;
  for (const [i, t] of all.entries()) {
    if (t.anchor.piece?.k !== "spot") continue;
    if (t.resolved && c.openThread !== t.id) continue;
    const tt = tOf(c.tickOf(t.anchor));
    if (shotOf(tt) !== at.shot) continue;
    // On its own frame every pin shows; through the rest of the shot only the open comment's, faded
    // (all of them at once got busy with several pins in a shot: Leo 2026-11-29, "do it").
    const on = pic.frame(tt) === at.frame, open = c.openThread === t.id;
    if (!on && !open) continue;
    list.push({ id: t.id, n: i + 1, spot: t.anchor.piece, on, open, t });
  }
  const d = c.draft;
  if (d?.k === "time" && d.piece?.k === "spot" && (shotOf(tOf(d.s)) === at.shot)) list.push({ id: null, n: n + 1, spot: d.piece, on: pic.frame(tOf(d.s)) === at.frame, open: true });
  if (drag && drag.mode === "new") list.push({ id: null, n: n + 1, spot: drag.now, on: true, open: true });

  /** A pointer's place on the picture, 0 to 1. */
  const spotAt = (e: { clientX: number; clientY: number }) => {
    const r = layer.current!.getBoundingClientRect();
    return { x: (e.clientX - r.left - box.x) / box.w, y: (e.clientY - r.top - box.y) / box.h };
  };
  const begin = (e: React.PointerEvent, id: string | null, mode: Drag["mode"], start: Spot2D) => {
    if (e.button !== 0) return;
    e.preventDefault();
    e.stopPropagation();
    const p = spotAt(e);
    const first: Drag = { id, mode, x0: p.x, y0: p.y, start, now: start, moved: false };
    setDrag(first);
    const move = (ev: PointerEvent) => {
      const q = spotAt(ev), g = dragRef.current;
      if (!g) return;
      const dx = q.x - g.x0, dy = q.y - g.y0;
      const moved = g.moved || Math.abs(dx * box.w) > CLICK_PX || Math.abs(dy * box.h) > CLICK_PX;
      let s: Spot2D;
      if (g.mode === "new") {
        s = moved ? { k: "spot", x: round(Math.min(g.x0, q.x)), y: round(Math.min(g.y0, q.y)), w: round(Math.abs(dx)), h: round(Math.abs(dy)) } : { k: "spot", x: round(g.x0), y: round(g.y0), w: 0, h: 0 };
        if (s.x + s.w > 1) s.w = round(1 - s.x);
        if (s.y + s.h > 1) s.h = round(1 - s.y);
      } else if (g.mode === "click") {
        s = g.start;
      } else if (g.mode === "move") {
        s = { ...g.start, x: round(Math.min(1 - g.start.w, g.start.x + dx)), y: round(Math.min(1 - g.start.h, g.start.y + dy)) };
      } else {
        // An edge or corner of a box: the opposite one stays.
        let { x, y, w, h } = g.start;
        const r = x + w, b = y + h;
        if (g.mode.includes("w")) x = Math.min(r, clamp(x + dx));
        if (g.mode.includes("e")) w = Math.max(0, clamp(r + dx) - x); else w = r - x;
        if (g.mode.includes("n")) y = Math.min(b, clamp(y + dy));
        if (g.mode.includes("s")) h = Math.max(0, clamp(b + dy) - y); else h = b - y;
        s = { k: "spot", x: round(x), y: round(y), w: round(w), h: round(h) };
      }
      setDrag({ ...g, now: s, moved });
    };
    const up = () => {
      removeEventListener("pointermove", move);
      removeEventListener("pointerup", up);
      const g = dragRef.current;
      setDrag(null);
      if (!g) return;
      if (g.mode === "new") {
        pic.setPinning(false);
        c.commentOnPicture(app.playhead(), g.now);
      } else if (!g.moved || g.mode === "click") {
        if (g.id) c.showThread(g.id);
      } else c.moveSpot(g.id, g.now);
    };
    addEventListener("pointermove", move);
    addEventListener("pointerup", up);
  };

  return (
    <div ref={layer} data-picture-pins className={cx("absolute inset-0", pic.pinning ? "cursor-crosshair" : "pointer-events-none")}
      onPointerDown={pic.pinning ? (e) => begin(e, null, "new", { k: "spot", ...spotAt(e), w: 0, h: 0 }) : undefined}>
      {list.map((p) => {
        const s = drag && drag.id === p.id && drag.mode !== "new" && p.id !== null ? drag.now : p.spot;
        const movable = p.id === null ? !!d : !!p.t && c.canMoveSpot(p.t);
        const left = box.x + s.x * box.w, top = box.y + s.y * box.h, isBox = s.w > 0 || s.h > 0;
        // While playing a pin is a small dot; off its own frame it's faded.
        const dot = at.playing && !p.open;
        return (
          <div key={p.id ?? "draft"} data-picture-pin={p.id ?? "draft"} className={cx("absolute", !p.on && p.id !== null && "opacity-45")} style={{ left, top, width: s.w * box.w, height: s.h * box.h }}>
            {isBox && !dot && <div className={cx("absolute inset-0 border border-dashed pointer-events-none", p.open ? "border-accent" : "border-white/80")} />}
            {isBox && p.open && movable && !at.playing && (["n", "s", "e", "w", "ne", "nw", "se", "sw"] as const).map((m) => (
              <span key={m} aria-hidden data-pin-edge={m} className={cx("absolute pointer-events-auto",
                m === "n" && "inset-x-1 -top-1 h-2 cursor-ns-resize", m === "s" && "inset-x-1 -bottom-1 h-2 cursor-ns-resize",
                m === "w" && "inset-y-1 -left-1 w-2 cursor-ew-resize", m === "e" && "inset-y-1 -right-1 w-2 cursor-ew-resize",
                m.length === 2 && "size-2 bg-accent", m === "nw" && "-left-1 -top-1 cursor-nwse-resize", m === "se" && "-right-1 -bottom-1 cursor-nwse-resize",
                m === "ne" && "-right-1 -top-1 cursor-nesw-resize", m === "sw" && "-left-1 -bottom-1 cursor-nesw-resize")}
                onPointerDown={(e) => begin(e, p.id, m, s)} />
            ))}
            <span data-pin-head className={cx("absolute -translate-x-1/2 -translate-y-1/2 rounded-full flex items-center justify-center tabular-nums select-none pointer-events-auto",
              dot ? "size-2" : "size-5 text-xs font-medium",
              p.open ? "bg-accent text-white" : "bg-text text-bg shadow-[0_0_0_1px_rgba(0,0,0,0.6)]",
              movable && !at.playing ? "cursor-grab active:cursor-grabbing" : "cursor-pointer")}
              data-info={p.id === null ? "Your new pin: drag it to move it" : `Comment ${p.n} on this spot: click to open it${movable ? ", drag to move it" : ""}`}
              onPointerDown={(e) => begin(e, p.id, movable && !at.playing ? "move" : "click", s)}>{dot ? "" : p.n}</span>
          </div>
        );
      })}
    </div>
  );
}

/**
 * The frame a pin is on, small, with the pin drawn on it: in its comment card (rec 3). From the filmstrip's
 * pictures (../video.ts thumb), so nothing more is decoded; nothing shows until the frame is made, or for a
 * picture this computer doesn't have.
 */
export function FrameStill({ tick, spot }: { tick: number; spot: Spot2D }) {
  const app = useApp();
  const pic = app.picture.track, edit = app.picture.edit;
  const canvas = useRef<HTMLCanvasElement>(null);
  const frame = pic.state === "linked" ? pic.frame(edit.secOf(tick)) : null;
  const [ready, setReady] = useState(false);
  useEffect(() => {
    if (frame === null) return;
    let tries = 0, timer = 0;
    const draw = () => {
      const b = pic.thumb(frame), el = canvas.current;
      if (!b || !el) { if (++tries < 40) timer = window.setTimeout(draw, 150); return; }
      const dpr = devicePixelRatio || 1, w = 112, h = Math.round((w * b.height) / b.width);
      el.width = w * dpr; el.height = h * dpr; el.style.width = `${w}px`; el.style.height = `${h}px`;
      const g = el.getContext("2d")!;
      g.scale(dpr, dpr);
      g.drawImage(b, 0, 0, w, h);
      const accent = getComputedStyle(el).getPropertyValue("--color-accent").trim() || "#0a84ff"; // ds-ok: fallback while the theme loads
      g.strokeStyle = accent; g.fillStyle = accent; g.lineWidth = 1;
      if (spot.w > 0 || spot.h > 0) { g.setLineDash([3, 2]); g.strokeRect(Math.round(spot.x * w) + 0.5, Math.round(spot.y * h) + 0.5, Math.max(1, Math.round(spot.w * w) - 1), Math.max(1, Math.round(spot.h * h) - 1)); }
      else { g.beginPath(); g.arc(spot.x * w, spot.y * h, 3.5, 0, Math.PI * 2); g.fill(); g.strokeStyle = "#fff"; g.stroke(); } // ds-ok: a white rim on the picture, any frame
      setReady(true);
    };
    draw();
    return () => clearTimeout(timer);
  }, [frame, spot.x, spot.y, spot.w, spot.h, pic]);
  if (frame === null) return null;
  return (
    <div data-frame-still className={cx("self-start rounded-1 overflow-hidden bg-black leading-[0]", !ready && "hidden")} data-info="The frame this comment is on, with its pin">
      <canvas ref={canvas} />
    </div>
  );
}
