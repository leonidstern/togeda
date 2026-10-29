// The project loader (Leo's pick 19, 2026-10-29): the Slab mark as a stereo
// level meter, its left and right halves moving together but not quite the
// same, each with a peak mark that holds, then falls. Shown over the timeline
// while the canvas and engine start and while another project opens. The
// browser's own Web Animations play the keyframes (no animation library);
// with reduced motion the meter stands still.

import { useEffect, useRef } from "react";

// The Slab (also the favicon and the Togeda Bridge icon) in a box with room
// beside it for the peak marks: viewBox -4 0 28 20, so the slab runs from 22%
// to 80% of the box's height.
const SLAB = "M0 4.4H20V16H15.23A5.6 5.6 0 1 0 4.77 16H0Z";
const BOX = "-4 0 28 20";
const W = 104, H = (W * 20) / 28;
const topPct = (v: number) => 80 - v * 58;

/** A level every 0.1 s for 3 s that loops: the last value is the first again. */
function wave(phase: number): number[] {
  const lv = Array.from({ length: 30 }, (_, i) =>
    Math.min(1, .5 + .42 * Math.abs(Math.sin(i * 1.13 + phase) * .7 + Math.sin(i * .31 + phase * .7) * .3)));
  lv.push(lv[0]);
  return lv;
}

/** Peak hold: 0.4 s, then a fall of 0.05 a step, worked out over two rounds so the loop joins up. */
function peaks(lv: number[]): number[] {
  let p = 0, hold = 0;
  const out: number[] = [];
  for (let round = 0; round < 2; round++) for (const v of lv) {
    if (v >= p) { p = v; hold = 4; } else if (hold > 0) hold--; else p = Math.max(v, p - .05);
    if (round === 1) out.push(p);
  }
  return out;
}

const SIDES = [
  { lv: wave(0), clip: (v: number) => `inset(${topPct(v).toFixed(1)}% 50% 0% 0%)`, peak: "left-[8%]" },
  { lv: wave(.9), clip: (v: number) => `inset(${topPct(v).toFixed(1)}% 0% 0% 50%)`, peak: "right-[8%]" },
].map((s) => ({ ...s, pk: peaks(s.lv) }));
const LOOP: KeyframeAnimationOptions = { duration: 3000, iterations: Infinity, easing: "linear" };
const peakY = (v: number) => `translateY(${((topPct(v) / 100) * H).toFixed(1)}px)`;

export function ProjectLoader() {
  const box = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (matchMedia("(prefers-reduced-motion: reduce)").matches) return;
    const halves = box.current!.querySelectorAll("svg.lit"), marks = box.current!.querySelectorAll("i.pk");
    const playing = SIDES.flatMap((s, i) => [
      halves[i].animate(s.lv.map((v) => ({ clipPath: s.clip(v) })), LOOP),
      marks[i].animate(s.pk.map((v) => ({ transform: peakY(v) })), LOOP),
    ]);
    return () => playing.forEach((a) => a.cancel());
  }, []);
  return (
    <div id="loading" role="status" className="absolute inset-0 grid place-content-center justify-items-center gap-2.5 bg-lane">
      <div ref={box} className="relative" style={{ width: W, height: H }} aria-hidden="true">
        <svg viewBox={BOX} className="absolute inset-0 size-full"><path d={SLAB} className="fill-seg" /></svg>
        {SIDES.map((s, i) => (
          <svg key={i} viewBox={BOX} className="lit absolute inset-0 size-full" style={{ clipPath: s.clip(.6) }}>
            <path d={SLAB} className="fill-white" />
          </svg>
        ))}
        {/* The two channels apart: a hairline in the background's color. */}
        <svg viewBox={BOX} className="absolute inset-0 size-full"><rect x="9.88" y="4" width=".24" height="12.4" className="fill-lane" /></svg>
        {SIDES.map((s, i) => (
          <i key={i} className={`pk absolute top-0 w-[4%] h-px bg-white ${s.peak}`} style={{ transform: peakY(.66) }} />
        ))}
      </div>
      <span className="text-sm text-text3">Opening the project</span>
    </div>
  );
}
