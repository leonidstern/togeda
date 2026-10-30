// The project loader (Leo's pick 19, 2026-10-29; round 2 of the moving logo, 2026-10-30): the
// Slab mark over "Opening the project", shown over the timeline while the canvas and engine start
// and while another project opens. While it's open the logo's four motions take turns back to
// back: Together, Playhead, the stereo meter with its peak marks (one round of the levels this
// loader always had), Speaker, and round again. The motions live in ui/slabMotion.js, shared with
// the guide's logo; the browser's own Web Animations play them (no animation library). With
// reduced motion the meter stands still.

import { useLayoutEffect, useRef } from "react";
import { playSlab, stillMeter, TURNS, type SlabLook } from "../../ui/slabMotion.js";

// The Slab in a box with room beside it for the peak marks: viewBox -4 0 28 20, so the slab runs
// from 22% to 80% of the box's height.
const BOX = "-4 0 28 20";
const W = 104, H = (W * 20) / 28;
// The loader's colors: the unlit Slab in the segment grey, lit white, cuts (the line between the
// channels, the speaker's arch) in the background's color.
const LOOK: SlabLook = { dim: { class: "fill-seg" }, lit: { class: "fill-white" }, cut: { class: "fill-lane" }, px: 28 / W, peaks: true };

export function ProjectLoader() {
  const svg = useRef<SVGSVGElement>(null);
  useLayoutEffect(() => {
    const el = svg.current!;
    if (matchMedia("(prefers-reduced-motion: reduce)").matches) { stillMeter(el, LOOK); return; }
    let turn = 0, open = true, playing: Animation[] = [];
    const next = () => {
      if (!open) return;
      playing = playSlab(el, TURNS[turn++ % TURNS.length], LOOK);
      Promise.all(playing.map((a) => a.finished)).then(next, () => {});
    };
    next();
    return () => { open = false; playing.forEach((a) => a.cancel()); };
  }, []);
  return (
    <div id="loading" role="status" className="absolute inset-0 grid place-content-center justify-items-center gap-2.5 bg-lane">
      <svg ref={svg} viewBox={BOX} width={W} height={H} aria-hidden="true" />
      <span className="text-sm text-text3">Opening the project</span>
    </div>
  );
}
