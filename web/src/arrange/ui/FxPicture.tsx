// The picture on a plug-in device (pluginPicture.ts draws it). On an EQ a
// click picks the nearest band, whose knobs the device then shows.

import { useEffect, useRef } from "react";
import { describe, draw, type Picture } from "./pluginPicture";

const token = (name: string) => getComputedStyle(document.documentElement).getPropertyValue(name).trim();

export function FxPicture({ pic, sel, onBand }: { pic: Picture; sel: number; onBand: (i: number) => void }) {
  const ref = useRef<HTMLCanvasElement>(null);
  useEffect(() => {
    const cv = ref.current;
    if (!cv) return;
    const r = cv.getBoundingClientRect(), dpr = devicePixelRatio || 1;
    if (!r.width) return;
    cv.width = Math.round(r.width * dpr);
    cv.height = Math.round(r.height * dpr);
    const g = cv.getContext("2d");
    if (!g) return;
    g.setTransform(dpr, 0, 0, dpr, 0, 0);
    draw(g, r.width, r.height, pic, sel, {
      curve: token("--color-accent"), grid: token("--color-seg"), text: token("--color-text3"),
      dot: token("--color-text"), disp: token("--color-lane"), mark: token("--color-yellow"),
    });
  });
  const eq = pic.kind === "eq" && pic.bands.length > 1;
  return (
    <canvas ref={ref} role="img" aria-label={describe(pic, sel)} className={eq ? "fx-pic block w-full h-16 bg-lane cursor-pointer" : "fx-pic block w-full h-16 bg-lane"}
      onClick={(e) => {
        if (pic.kind !== "eq") return;
        const r = e.currentTarget.getBoundingClientRect();
        const x = (e.clientX - r.left) / r.width;
        let best = 0;
        pic.bands.forEach((b, i) => {
          const bx = Math.log(b.f / 20) / Math.log(1000);
          if (Math.abs(bx - x) < Math.abs(Math.log(pic.bands[best].f / 20) / Math.log(1000) - x)) best = i;
        });
        onBand(best);
      }} />
  );
}
