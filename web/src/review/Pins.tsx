// Pins on a reviewer's picture (the computer layout of ./Phone.tsx; picture pins
// rec 4, Leo 2026-11-29): Pin in the toolbar, then a click on a point of the
// frame or a drag over a box starts the comment on that spot, kept as parts of
// the picture so it sits in the same place at any window size. A pin shows on
// its own frame and, while its comment is open, faded through the rest of its
// shot (cut mark to cut mark); while playing only as a small dot. A click on a
// pin opens its comment. Same look as the editor's (../arrange/ui/PicturePins.tsx).

import { useEffect, useRef, useState } from "react";
import { cx } from "../ui/kit";

export type Spot = { k: "spot"; x: number; y: number; w: number; h: number };
export type PinThread = { id: string; n: number; at: number | null; done: boolean; spot?: Spot | null };

/** Under this many pixels a drag is a click: a point, not a box. */
const CLICK_PX = 5;
const clamp = (v: number) => Math.max(0, Math.min(1, v));
const round = (v: number) => Math.round(clamp(v) * 10000) / 10000;

/** Where the picture is drawn inside its host: the video keeps its shape (object-contain), so there can be bars. */
function contentBox(w0: number, h0: number, aspect: number) {
  const w = Math.min(w0, h0 * aspect), h = w / aspect;
  return { x: (w0 - w) / 2, y: (h0 - h) / 2, w, h };
}

export function ReviewPins({ aspect, threads, time, fps, shotOf, open, draft, pinning, playing, onPlace, onOpen }: {
  /** The picture's width over its height. */
  aspect: number;
  threads: PinThread[];
  /** Seconds into the mix now. */
  time: number;
  fps: number;
  /** Which shot a time in the mix is in. */
  shotOf: (t: number) => number;
  open: string | null;
  /** The new comment's spot, while its box is open. */
  draft: { at: number; spot: Spot } | null;
  pinning: boolean;
  playing: boolean;
  onPlace: (spot: Spot) => void;
  onOpen: (id: string) => void;
}) {
  const layer = useRef<HTMLDivElement>(null);
  const [size, setSize] = useState({ w: 0, h: 0 });
  const [drag, setDrag] = useState<{ x0: number; y0: number; now: Spot } | null>(null);
  const dragRef = useRef(drag);
  dragRef.current = drag;
  useEffect(() => {
    const el = layer.current;
    if (!el) return;
    const ro = new ResizeObserver(() => setSize({ w: el.clientWidth, h: el.clientHeight }));
    ro.observe(el);
    return () => ro.disconnect();
  }, []);

  const box = contentBox(size.w, size.h, aspect);
  const spotAt = (e: { clientX: number; clientY: number }) => {
    const r = layer.current!.getBoundingClientRect();
    return { x: (e.clientX - r.left - box.x) / box.w, y: (e.clientY - r.top - box.y) / box.h };
  };
  const begin = (e: React.PointerEvent) => {
    if (e.button !== 0) return;
    e.preventDefault();
    const p = spotAt(e);
    setDrag({ x0: p.x, y0: p.y, now: { k: "spot", x: round(p.x), y: round(p.y), w: 0, h: 0 } });
    const move = (ev: PointerEvent) => {
      const g = dragRef.current, q = spotAt(ev);
      if (!g) return;
      const dx = q.x - g.x0, dy = q.y - g.y0;
      const moved = Math.abs(dx * box.w) > CLICK_PX || Math.abs(dy * box.h) > CLICK_PX;
      const s: Spot = moved ? { k: "spot", x: round(Math.min(g.x0, q.x)), y: round(Math.min(g.y0, q.y)), w: round(Math.abs(dx)), h: round(Math.abs(dy)) }
        : { k: "spot", x: round(g.x0), y: round(g.y0), w: 0, h: 0 };
      if (s.x + s.w > 1) s.w = round(1 - s.x);
      if (s.y + s.h > 1) s.h = round(1 - s.y);
      setDrag({ ...g, now: s });
    };
    const up = () => {
      removeEventListener("pointermove", move);
      removeEventListener("pointerup", up);
      const g = dragRef.current;
      setDrag(null);
      if (g) onPlace(g.now);
    };
    addEventListener("pointermove", move);
    addEventListener("pointerup", up);
  };

  const frame = (t: number) => Math.round(t * fps);
  const shot = shotOf(time);
  type Shown = { id: string | null; n: number; spot: Spot; on: boolean; open: boolean };
  const list: Shown[] = [];
  for (const t of threads) {
    if (!t.spot || t.at === null) continue;
    if (t.done && open !== t.id) continue;
    if (shotOf(t.at) !== shot) continue;
    const on = frame(t.at) === frame(time), isOpen = open === t.id;
    if (!on && !isOpen) continue;
    list.push({ id: t.id, n: t.n, spot: t.spot, on, open: isOpen });
  }
  if (draft && shotOf(draft.at) === shot) list.push({ id: null, n: threads.length + 1, spot: draft.spot, on: frame(draft.at) === frame(time), open: true });
  if (drag) list.push({ id: null, n: threads.length + 1, spot: drag.now, on: true, open: true });

  return (
    <div ref={layer} data-review-pins className={cx("absolute inset-0", pinning ? "cursor-crosshair" : "pointer-events-none")}
      onPointerDown={pinning ? begin : undefined}>
      {box.w > 0 && list.map((p) => {
        const s = p.spot, isBox = s.w > 0 || s.h > 0, dot = playing && !p.open;
        return (
          <div key={p.id ?? "draft"} data-review-pin={p.id ?? "draft"} className={cx("absolute", !p.on && p.id !== null && "opacity-45")}
            style={{ left: box.x + s.x * box.w, top: box.y + s.y * box.h, width: s.w * box.w, height: s.h * box.h }}>
            {isBox && !dot && <div className={cx("absolute inset-0 border border-dashed pointer-events-none", p.open ? "border-accent" : "border-white/80")} />}
            <span aria-label={p.id ? `Comment ${p.n} on this spot` : "Your new pin"} data-pin-head
              className={cx("absolute -translate-x-1/2 -translate-y-1/2 rounded-full flex items-center justify-center tabular-nums select-none cursor-pointer",
                pinning ? "pointer-events-none" : "pointer-events-auto",
                dot ? "size-2" : "size-5 text-xs font-medium",
                p.open ? "bg-accent text-white" : "bg-text text-bg shadow-[0_0_0_1px_rgba(0,0,0,0.6)]")}
              onClick={() => p.id && onOpen(p.id)}>{dot ? "" : p.n}</span>
          </div>
        );
      })}
    </div>
  );
}
