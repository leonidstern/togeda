// The picture on a plug-in device (pluginPicture.ts draws it). On an EQ a
// click picks the nearest band, whose knobs the device then shows. With
// `live` (a compressor or gate running here) it redraws each frame while
// the signal moves: the dot on the curve (green while a gate is open), a
// compressor's squash bar, an EQ's or filter's spectrum and measured curve,
// a saturator's dot, an LFO's moving dot, a width's correlation needle.

import { useEffect, useRef } from "react";
import { BANDS, describe, draw, type Live, type Picture } from "./pluginPicture";
import { onFrame } from "./meters";

const token = (name: string) => getComputedStyle(document.documentElement).getPropertyValue(name).trim();

export function FxPicture({ pic, sel, onBand, live }: { pic: Picture; sel: number; onBand: (i: number) => void; live?: () => Live | null }) {
  const ref = useRef<HTMLCanvasElement>(null);
  const paint = (now?: Live) => {
    const cv = ref.current;
    if (!cv) return;
    const r = cv.getBoundingClientRect(), dpr = devicePixelRatio || 1;
    if (!r.width) return;
    if (cv.width !== Math.round(r.width * dpr) || cv.height !== Math.round(r.height * dpr)) {
      cv.width = Math.round(r.width * dpr);
      cv.height = Math.round(r.height * dpr);
    }
    const g = cv.getContext("2d");
    if (!g) return;
    g.setTransform(dpr, 0, 0, dpr, 0, 0);
    draw(g, r.width, r.height, pic, sel, {
      curve: token("--color-accent"), grid: token("--color-fill-2"), text: token("--color-fg-3"),
      dot: token("--color-fg"), disp: token("--color-page"), mark: token("--color-warning"), gr: token("--color-warning"), open: token("--color-level"),
    }, now);
  };
  const paintRef = useRef(paint);
  paintRef.current = paint;
  const picRef = useRef(pic);
  picRef.current = pic;
  const liveRef = useRef(live);
  liveRef.current = live;
  const shown = useRef<Live | undefined>(undefined);
  useEffect(() => paint(shown.current));

  const meters = !!live;
  useEffect(() => {
    if (!meters) { shown.current = undefined; return; }
    // The squash falls back over 300 ms, as a compressor's meter does; the
    // input dot falls 24 dB a second. A short gap in the levels holds.
    // An EQ's spectrum jumps up and falls back over 80 ms; its measured
    // curve (out minus in, where something goes in) averages over a second
    // and stays when playback stops.
    // The output level and correlation follow as the input does; an LFO's dot runs while levels come.
    let gr: number | null = null, inDb: number | null = null, outDb: number | null = null, corr: number | null = null;
    let reported = false, gap = 0, drawn = "", t = 0;
    let spectrum: Float32Array | null = null;
    const curve: (number | null)[] = Array(BANDS).fill(null);
    return onFrame((dt) => {
      const now = liveRef.current?.() ?? null;
      if (now) {
        gap = 0;
        reported = now.reported;
        gr = now.gr === null ? null : gr === null || now.gr < gr ? now.gr : gr + (now.gr - gr) * (1 - Math.exp(-dt / 0.3));
        inDb = now.inDb === null ? null : inDb === null || now.inDb > inDb ? now.inDb : Math.max(now.inDb, inDb - 24 * dt);
        outDb = now.outDb == null ? null : outDb === null || now.outDb > outDb ? now.outDb : Math.max(now.outDb, outDb - 24 * dt);
        corr = now.corr == null ? null : corr === null ? now.corr : corr + (now.corr - corr) * (1 - Math.exp(-dt / 0.15));
        t += dt;
      } else if ((gap += dt) > 0.25) { gr = null; inDb = null; outDb = null; corr = null; }
      const bi = now?.bandsIn, bo = now?.bandsOut;
      if (bo) {
        spectrum ??= new Float32Array(BANDS).fill(-100);
        const k = 1 - Math.exp(-dt / 0.08), a = 1 - Math.exp(-dt / 1);
        for (let i = 0; i < BANDS; i++) {
          spectrum[i] = bo[i] > spectrum[i] ? bo[i] : spectrum[i] + (bo[i] - spectrum[i]) * k;
          if (bi && bi[i] > -70) { const d = bo[i] - bi[i], c = curve[i]; curve[i] = c === null ? d : c + (d - c) * a; }
        }
      } else if (spectrum) {
        for (let i = 0; i < BANDS; i++) spectrum[i] -= 40 * dt; // stopped: falls away
        if (spectrum.every((d) => d < -90)) spectrum = null;
      }
      let sum = 0;
      if (spectrum) for (let i = 0; i < BANDS; i++) sum += Math.round(spectrum[i]) * (i + 1);
      const moving = picRef.current.kind === "lfo" && gap === 0;
      const key = `${gr?.toFixed(1)}|${inDb?.toFixed(0)}|${outDb?.toFixed(0)}|${corr?.toFixed(2)}|${reported}|${sum}|${curve.map((c) => c?.toFixed(1)).join()}|${moving ? t : ""}`;
      if (key === drawn) return;
      drawn = key;
      shown.current = { gr, inDb, outDb, corr, reported, spectrum, curve, t: gap === 0 && now ? t : undefined };
      paintRef.current(shown.current);
    });
  }, [meters]);

  const eq = pic.kind === "eq" && pic.bands.length > 1;
  return (
    <canvas ref={ref} role="img" aria-label={describe(pic, sel)} className={eq ? "fx-pic block w-full h-16 bg-page cursor-pointer" : "fx-pic block w-full h-16 bg-page"}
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
