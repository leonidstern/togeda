// The mix as a scrub bar, shared by a reviewer's page (./Phone.tsx) and the listen view (../arrange/ui/Listen.tsx),
// and the phone width both lay out for (the editor's toolbar too).

import { useEffect, useRef, useState } from "react";
import { Button } from "react-aria-components";
import { personColor } from "../palette";
import { cx } from "../ui/kit";

/** Under 700 px wide (a phone, as the review page's phone layout): React re-renders when it changes. */
export function usePhone(): boolean {
  const [q] = useState(() => matchMedia("(max-width: 699px)"));
  const [on, setOn] = useState(q.matches);
  useEffect(() => {
    const f = () => setOn(q.matches);
    q.addEventListener("change", f);
    return () => q.removeEventListener("change", f);
  }, [q]);
  return on;
}

/** A comment's pin on the scrub bar: its number, seconds into the mix (null: the whole song) and who wrote it. */
export type ScrubPin = { id: string; n: number; at: number | null; done: boolean; name: string; color?: string };

/** The mix as a scrub bar: its waveform, the comment pins above it and the playhead. Drag or tap to move. */
export function Scrub<T extends ScrubPin>({ duration, peaks, time, threads, open, onSeek, onPin, sections, height: H }: {
  duration: number; peaks: Float32Array; time: number; threads: T[]; open: string | null; onSeek: (s: number) => void; onPin: (t: T) => void;
  /** The song's sections, named under the waveform. */
  sections: { s: number; name: string }[];
  height: number;
}) {
  const canvas = useRef<HTMLCanvasElement>(null);
  const box = useRef<HTMLDivElement>(null);
  const [w, setW] = useState(0);
  useEffect(() => {
    const el = box.current;
    if (!el) return;
    const ro = new ResizeObserver(() => setW(el.clientWidth));
    ro.observe(el);
    return () => ro.disconnect();
  }, []);
  useEffect(() => {
    const c = canvas.current;
    if (!c || !w) return;
    const dpr = devicePixelRatio || 1;
    c.width = Math.round(w * dpr); c.height = Math.round(H * dpr);
    const g = c.getContext("2d")!;
    g.scale(dpr, dpr);
    g.clearRect(0, 0, w, H);
    const css = getComputedStyle(document.documentElement);
    const played = time / duration;
    for (let x = 0; x < w; x += 2) {
      const i0 = Math.floor((x / w) * peaks.length), i1 = Math.max(i0 + 1, Math.floor(((x + 2) / w) * peaks.length));
      let v = 0;
      for (let i = i0; i < i1 && i < peaks.length; i++) v = Math.max(v, peaks[i]);
      const h = Math.max(1, v * (H - 6));
      g.fillStyle = x / w < played ? css.getPropertyValue("--color-track-7") : css.getPropertyValue("--color-fill-4");
      g.fillRect(x, (H - h) / 2, 1.5, h);
    }
  }, [w, time, peaks, duration, H]);
  const toTime = (clientX: number) => {
    const rect = box.current!.getBoundingClientRect();
    return ((clientX - rect.left) / rect.width) * duration;
  };
  return (
    <div className={H > 60 ? "pt-6" : "px-4 pt-6 pb-1"}>
      <div ref={box} id="review-scrub" className="relative touch-none" style={{ height: H }}
        onPointerDown={(e) => { (e.target as HTMLElement).setPointerCapture(e.pointerId); onSeek(toTime(e.clientX)); }}
        onPointerMove={(e) => { if (e.buttons) onSeek(toTime(e.clientX)); }}>
        <canvas ref={canvas} className="block w-full" style={{ height: H }} />
        <span className="absolute top-0 bottom-0 w-[2px] -ml-px bg-white pointer-events-none" style={{ left: `${(time / duration) * 100}%` }} />
        {threads.filter((t) => t.at !== null && !t.done).map((t) => (
          <Button key={t.id} data-pin={t.id} aria-label={`Comment ${t.n} by ${t.name}`} onPress={() => onPin(t)}
            className={cx("absolute -top-6 -translate-x-1/2 min-w-[22px] h-ctl-sm px-1 border-0 rounded-[11px_11px_11px_2px] text-page text-xs font-medium shadow-[0_1px_3px_rgba(0,0,0,0.5)]",
              open === t.id && "outline-2 outline-solid outline-white")}
            style={{ left: `${((t.at ?? 0) / duration) * 100}%`, background: t.color ?? personColor(t.name) }}>{t.n}</Button>
        ))}
      </div>
      {sections.length > 0 && (
        // Each name gets its section's width, on up to two lines; one too narrow for a word shows only its line.
        <div id="review-sections" className="relative h-[30px] mt-1 overflow-hidden">
          {sections.map((x, i) => {
            const a = x.s / duration, b = (sections[i + 1]?.s ?? duration) / duration;
            return (
              <span key={i} data-section={x.name} className="absolute top-0 h-full pl-1 border-l border-fill-4-solid text-micro leading-[13px] text-fg-2 overflow-hidden break-words"
                style={{ left: `${a * 100}%`, width: `${(b - a) * 100}%` }}>{(b - a) * w >= 28 ? x.name : ""}</span>
            );
          })}
        </div>
      )}
    </div>
  );
}
