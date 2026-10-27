// Meters on plug-in devices (Leo 2026-10-27, designs
// https://claude.ai/artifact/UEF3ZvnHBucMZY22um8r11): in and out bars at a
// device's right edge, as between Live's devices, and a gate's light. They
// read the bridge's levels for the block playing now (BridgeClient.levelNow)
// once a frame, from one shared animation loop, and draw outside React.

import { useEffect, useRef, useState, type RefObject } from "react";
import type { BridgeClient } from "../bridge/client";

type Tick = (dt: number) => void;
const ticks = new Set<Tick>();
let raf = 0, last = 0;
function loop(now: number) {
  const dt = Math.min(0.1, (now - last) / 1000);
  last = now;
  for (const t of ticks) t(dt);
  raf = ticks.size ? requestAnimationFrame(loop) : 0;
}
/** Calls `fn` once a frame with the seconds since the last one, until the returned function is called. */
export function onFrame(fn: Tick): () => void {
  ticks.add(fn);
  if (!raf) { last = performance.now(); raf = requestAnimationFrame(loop); }
  return () => { ticks.delete(fn); };
}

/**
 * Asks the bridge for a device's levels while its card is on screen and
 * the plug-in runs here; true while they're on.
 */
export function useMeterOn(bridge: BridgeClient, track: string, key: string, running: boolean, el: RefObject<HTMLElement | null>): boolean {
  const [seen, setSeen] = useState(false);
  useEffect(() => {
    const node = el.current;
    if (!node || typeof IntersectionObserver === "undefined") return setSeen(true);
    const io = new IntersectionObserver(([e]) => setSeen(e.isIntersecting));
    io.observe(node);
    return () => io.disconnect();
  }, [el]);
  const on = running && seen;
  useEffect(() => {
    if (!on) return;
    bridge.meter(track, key, true);
    return () => bridge.meter(track, key, false);
  }, [bridge, track, key, on]);
  return on;
}

const FALL = 24;   // dB a second, as Live's meters fall
const FLOOR = -60, TOP = 3;
/** dB after a peak: jumps up, falls back slowly; FLOOR - 1 when silent. */
const follow = (cur: number, v: number | null, dt: number) => (v !== null && v > cur ? v : Math.max(FLOOR - 1, cur - FALL * dt));

function bar(cv: HTMLCanvasElement, db: number, c: { bg: string; ok: string; warn: string; over: string }) {
  const dpr = devicePixelRatio || 1, w = cv.clientWidth, h = cv.clientHeight;
  if (!w || !h) return;
  if (cv.width !== Math.round(w * dpr) || cv.height !== Math.round(h * dpr)) { cv.width = Math.round(w * dpr); cv.height = Math.round(h * dpr); }
  const g = cv.getContext("2d");
  if (!g) return;
  g.setTransform(dpr, 0, 0, dpr, 0, 0);
  g.fillStyle = c.bg;
  g.fillRect(0, 0, w, h);
  const y = (d: number) => h - ((Math.min(TOP, d) - FLOOR) / (TOP - FLOOR)) * h;
  // green to -10 dB, yellow to 0 dB, red above
  const seg = (from: number, to: number, col: string) => {
    if (db <= from) return;
    g.fillStyle = col;
    g.fillRect(0, y(Math.min(db, to)), w, y(from) - y(Math.min(db, to)));
  };
  seg(FLOOR, -10, c.ok); seg(-10, 0, c.warn); seg(0, TOP, c.over);
}

const token = (name: string) => getComputedStyle(document.documentElement).getPropertyValue(name).trim();

/** In and out levels, two thin bars down a device's right edge. */
export function IoMeter({ bridge, track, slot }: { bridge: BridgeClient; track: string; slot: string }) {
  const inRef = useRef<HTMLCanvasElement>(null), outRef = useRef<HTMLCanvasElement>(null);
  useEffect(() => {
    const c = { bg: token("--color-lane"), ok: token("--color-green"), warn: token("--color-yellow"), over: token("--color-red") };
    let i = FLOOR - 1, o = FLOOR - 1, drawn = "";
    return onFrame((dt) => {
      const l = bridge.levelNow(track, slot);
      i = follow(i, l?.in ?? null, dt);
      o = follow(o, l?.out ?? null, dt);
      const key = `${i.toFixed(1)}|${o.toFixed(1)}`;
      if (key === drawn || !inRef.current || !outRef.current) return;
      drawn = key;
      bar(inRef.current, i, c);
      bar(outRef.current, o, c);
    });
  }, [bridge, track, slot]);
  return (
    <div className="fx-io w-[9px] flex-none flex gap-px py-1.5 pr-[3px]" role="img" aria-label="Levels in and out" data-fx-io={slot}>
      <canvas ref={inRef} className="block w-[3px] h-full" />
      <canvas ref={outRef} className="block w-[3px] h-full" />
    </div>
  );
}

/** A gate's light: green while the signal is over its threshold. */
export function GateLed({ bridge, track, slot, th }: { bridge: BridgeClient; track: string; slot: string; th: number }) {
  const ref = useRef<HTMLElement>(null);
  useEffect(() => {
    let hold = 0, was = false;
    return onFrame((dt) => {
      const l = bridge.levelNow(track, slot);
      hold = l && l.in > th ? 0.05 : Math.max(0, hold - dt);
      const open = hold > 0;
      if (open === was || !ref.current) return;
      was = open;
      ref.current.dataset.open = open ? "1" : "";
    });
  }, [bridge, track, slot, th]);
  return <i ref={ref} data-fx-gate={slot} aria-hidden="true"
    className="block size-[7px] rounded-full flex-none bg-ctl data-[open=1]:bg-green data-[open=1]:shadow-[0_0_5px_var(--color-green)]" />;
}
