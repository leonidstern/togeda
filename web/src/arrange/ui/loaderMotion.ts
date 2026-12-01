// The project loader's Slab (Leo's pick 19, round 2 of the moving logo): its size, colors and the
// four motions taking turns. Shared by the loader over the timeline (ProjectLoader.tsx) and the
// one the page shows from its first moment, before the app has loaded (arrange.html, ../boot.ts),
// so both look the same. No React here: boot.ts stays a small file that loads at once.

import { playSlab, stillMeter, TURNS, type SlabLook } from "../../ui/slabMotion.js";

// The Slab in a box with room beside it for the peak marks: viewBox -4 0 28 20, so the slab runs
// from 22% to 80% of the box's height.
export const BOX = "-4 0 28 20";
export const W = 104, H = (W * 20) / 28;
// The loader's colors: the unlit Slab in the segment grey, lit white, cuts (the line between the
// channels, the speaker's arch) in the background's color.
const LOOK: SlabLook = { dim: { class: "fill-fill-2" }, lit: { class: "fill-white" }, cut: { class: "fill-page" }, px: 28 / W, peaks: true };

/**
 * Plays the motions back to back in the svg (Together, Playhead, the stereo meter with its peak
 * marks, Speaker, and round again); with reduced motion the meter stands still. Stops when the
 * returned function is called or the svg leaves the page.
 */
export function runLoader(el: SVGSVGElement): () => void {
  if (matchMedia("(prefers-reduced-motion: reduce)").matches) { stillMeter(el, LOOK); return () => {}; }
  let turn = 0, open = true, playing: Animation[] = [];
  const next = () => {
    if (!open || !el.isConnected) return;
    playing = playSlab(el, TURNS[turn++ % TURNS.length], LOOK);
    Promise.all(playing.map((a) => a.finished)).then(next, () => {});
  };
  next();
  return () => { open = false; playing.forEach((a) => a.cancel()); };
}
