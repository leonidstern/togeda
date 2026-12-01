// Clip View waveform editor (Detail View, Leo 2026-10-27): the selected clip
// with some of its source on either side, dimmed. Drag the S and E flags to
// trim, the squares to set the fades and the diamonds to bend them,
// the dashed line for clip gain. Click the line to put a point on it (Pro
// Tools' clip gain), drag a point to shape the line, double-click or
// Option-click a point to remove it; dragging the line between points moves
// all of it. On a warped clip, yellow warp markers
// (Live's): double-click the waveform to add one (it snaps to a nearby
// transient, drawn as a small grey tick), drag one to move it, double-click
// it to delete it; you hear the change when you let go (pre-rendered, see
// ../warp.ts). As in Live, dragging across the waveform selects time on the
// clip (the arrangement's range, so Delete, Split, Cut and Copy act on it),
// and only the bar numbers move the playhead (Leo 2026-10-28, "clip edit why
// its now just jumping on timeline instead of selecting it"). Drawn on a 2D
// canvas, redrawn when the clip, the range, the playhead or someone's cursor moves.
// A Clip FX preview shows here too (Leo 2026-10-31, "inside clip also should
// be playhead"): the part it plays washed yellow and a yellow line, with a
// head on the ruler, where it plays now.
// Zoom (Leo 2026-11-08, picks Z1, Z2, Z4): Cmd+scroll, Option+scroll or a
// pinch zooms at the pointer and scroll moves along, as on the timeline;
// dragging up or down on the bar numbers zooms at the pointer (Live), sideways
// moves along; double-clicking them shows the whole clip again.

import { useEffect, useRef, useState } from "react";
import { dark } from "../canvas";
import { C } from "../../palette";
import { dragEnded, dragStarted } from "../drags";
import { DEFAULT_FADE_FRAMES, GAIN_PTS_MAX, PPQ, bendOf, fadeGain, gainLineDb, isWarped, tidyGainPts, type Clip, type FadeShape, type Fades, type GainPt, type Span } from "../model";
import { MIN_MARKER_BEATS, type WarpMarker } from "../warpmap";
import { info } from "../info";
import { rulerMarks } from "../rulerMarks";
import { isMac } from "../keys";
import { useApp } from "./ctx";
import { clipPreviewAt } from "./ProcessView";

const RULER = 24;
const PAD_Y = 10;
const GAIN_MIN = -36, GAIN_MAX = 12; // the dashed line's range; the field takes -70 to +24
const font = "10px -apple-system, BlinkMacSystemFont, 'SF Pro Text', Inter, sans-serif";

type Draft = { span?: Span; fades?: Fades; gainDb?: number; wm?: WarpMarker[]; gp?: GainPt[] };
type Grab = "fade-in" | "fade-out" | "curve-in" | "curve-out" | "start" | "end" | "gain" | "gain-pt" | "marker" | "range" | "ruler";
/** Pixels of a ruler drag (up or down) that zoom 2x. */
const RULER_ZOOM_PX = 80;
const WARP = C.yellow;

/** Where a fade's diamond sits: halfway along it, on its curve (a fade out mirrors its fade in). */
function diamond(x0: number, x1: number, shape: FadeShape, top: number, bottom: number): [number, number] {
  const y = bottom - fadeGain(shape, 0.5) * (bottom - top);
  return [(x0 + x1) / 2, Math.max(top + 6, Math.min(bottom - 6, y))];
}

const dbToGain = (db: number) => Math.pow(10, db / 20);
const fmtDb = (db: number) => `${db > 0 ? "+" : db < 0 ? "−" : ""}${Math.abs(db).toFixed(1)} dB`;
const clamp = (v: number, a: number, b: number) => Math.max(a, Math.min(b, v));

/** The fades the engine plays: saved ones, else a 4 ms declick on edges that cut into the source. */
export function fadesOf(c: Pick<Clip, "fades" | "span">, frames: number | undefined): Fades {
  return c.fades ?? [c.span.o > 0 ? DEFAULT_FADE_FRAMES : 0, frames !== undefined && c.span.o + c.span.n < frames ? DEFAULT_FADE_FRAMES : 0, "lin", "lin"];
}

export function ClipEditor({ clip, color }: { clip: Clip; color: string }) {
  const app = useApp();
  const { model, media, canEdit } = app;
  const box = useRef<HTMLDivElement>(null);
  const cv = useRef<HTMLCanvasElement>(null);
  const [draft, setDraft] = useState<Draft>({});
  const grab = useRef<{ kind: Grab; moved: boolean; y0: number; b0: number; marker: number; pt: number; x0: number; view?: [number, number] } | null>(null);
  // The zoomed view of this clip (ticks), or the whole clip when null; a new clip starts whole.
  const [zoom, setZoom] = useState<{ clip: string; v0: number; v1: number } | null>(null);
  const base = useRef<{ key: string; canvas: HTMLCanvasElement } | null>(null);

  // A committed draft stays drawn until the model hands back the new clip, so
  // the handle doesn't spring back for a frame on release.
  useEffect(() => { if (!grab.current) setDraft({}); }, [clip]);
  const span = draft.span ?? clip.span;
  const audio = clip.blob ? media.get(clip.blob) : undefined;
  const fades = draft.fades ?? fadesOf(clip, audio?.frames);
  const gainDb = draft.gainDb ?? clip.gainDb;
  const gp = draft.gp ?? clip.gp;
  /** The line's dB at a source frame. */
  const lineDb = (f: number) => gainLineDb({ gainDb, gp }, f);
  // The clip as drawn: with the draft's span and markers.
  const dc: Clip = { ...clip, span, wm: draft.wm ?? clip.wm };
  const warped = isWarped(clip);
  const map = model.warpMap(dc);
  const onsets = warped && clip.blob ? app.onsets(clip.blob) : null;
  /** The tick a source frame plays on (the clip's own map). */
  const tickOf = (f: number) => span.s + model.srcToTicks(dc, f - span.o, span.o);
  const s = span.s, e = span.s + model.srcToTicks(dc, span.n);
  // The view: the clip, plus a tenth of it (at least a beat) on either side.
  const pad = Math.max((clip.span.n ? model.srcToTicks(clip, clip.span.n) : PPQ) * 0.1, PPQ);
  const f0 = Math.max(0, clip.span.s - pad), f1 = clip.span.s + model.srcToTicks(clip, clip.span.n) + pad;
  const zoomed = zoom && zoom.clip === clip.id ? zoom : null;
  const v0 = zoomed?.v0 ?? f0, v1 = zoomed?.v1 ?? f1;
  /** Shows `a` to `b`, kept inside the whole view and no closer than about 4 px a sample. */
  const view = (a: number, b: number) => {
    const w = box.current?.clientWidth ?? 1;
    const least = Math.max(1, model.srcToTicks(clip, Math.max(8, w / 4)));
    let len = clamp(b - a, Math.min(least, f1 - f0), f1 - f0);
    if (len >= f1 - f0 - 1e-6) { setZoom(null); return; }
    const start = clamp(a + (b - a - len) / 2, f0, f1 - len);
    setZoom({ clip: clip.id, v0: start, v1: start + len });
  };
  /** Zooms by `k` (over 1: in) keeping the tick under `px` where it is. */
  const zoomAt = (px: number, k: number, from: [number, number] = [v0, v1]) => {
    const w = box.current?.clientWidth ?? 1, [a, b] = from;
    const at = a + (px / w) * (b - a), len = (b - a) / k;
    view(at - (px / w) * len, at - (px / w) * len + len);
  };
  // The wheel: a listener of our own, since React's can't stop the page from zooming too.
  const wheel = useRef<(ev: WheelEvent) => void>(() => {});
  wheel.current = (ev) => {
    ev.preventDefault();
    const r = box.current!.getBoundingClientRect(), px = ev.clientX - r.left;
    const d = (ev.deltaY || ev.deltaX) * (ev.deltaMode === 1 ? 33 : 1);
    if (ev.ctrlKey || ev.metaKey || ev.altKey) { zoomAt(px, Math.exp(-clamp(d, -25, 25) * 0.01)); return; } // up or a spread: in
    if (!zoomed) return;
    const by = ((ev.shiftKey ? ev.deltaY : ev.deltaX || ev.deltaY) / r.width) * (v1 - v0);
    view(v0 + by, v1 + by);
  };
  useEffect(() => {
    const el = cv.current;
    if (!el) return;
    const on = (ev: WheelEvent) => wheel.current(ev);
    el.addEventListener("wheel", on, { passive: false });
    return () => el.removeEventListener("wheel", on);
  }, []);

  const geom = () => {
    const w = box.current?.clientWidth ?? 1, h = box.current?.clientHeight ?? 1;
    const x = (t: number) => ((t - v0) / (v1 - v0)) * w;
    const tick = (px: number) => v0 + (px / w) * (v1 - v0);
    const top = RULER + PAD_Y, bottom = h - PAD_Y;
    const gainY = (db: number) => bottom - ((clamp(db, GAIN_MIN, GAIN_MAX) - GAIN_MIN) / (GAIN_MAX - GAIN_MIN)) * (bottom - top);
    return { w, h, x, tick, top, bottom, gainY };
  };

  function draw() {
    const el = cv.current, b = box.current;
    if (!el || !b) return;
    const { w, h, x, top, bottom, gainY } = geom();
    const dpr = devicePixelRatio || 1;
    if (el.width !== Math.round(w * dpr) || el.height !== Math.round(h * dpr)) {
      el.width = Math.round(w * dpr); el.height = Math.round(h * dpr);
      el.style.width = `${w}px`; el.style.height = `${h}px`;
    }
    // Everything but the playhead and cursors is drawn once per change into
    // `base`, so playing redraws only those (S4: the waveform went pixel by
    // pixel every frame).
    const wave = clip.blob ? media.wave(clip.blob) : undefined;
    const sigs = model.tempoMap().sigStarts().map((sg) => ({ bar: sg.bar, tick: sg.tick, tpb: (PPQ * 4 * sg.n) / sg.d, beat: (PPQ * 4) / sg.d }));
    const key = JSON.stringify([el.width, el.height, v0, v1, span, gainDb, gp, grab.current?.kind === "gain-pt" ? grab.current.pt : -1, fades, color, wave?.peaks.length ?? -1, audio?.frames ?? -1, sigs,
      warped && map?.sig(), onsets?.length ?? -1, grab.current?.kind === "marker" ? grab.current.marker : -1]);
    if (!base.current || base.current.key !== key) {
      const c = base.current?.canvas ?? document.createElement("canvas");
      c.width = el.width; c.height = el.height;
      const g = c.getContext("2d")!;
      g.setTransform(dpr, 0, 0, dpr, 0, 0);
      g.clearRect(0, 0, w, h);
      g.fillStyle = C.track;
      g.fillRect(0, RULER, w, h - RULER);
      g.fillStyle = C.panel;
      g.fillRect(0, 0, w, RULER);
      g.fillStyle = C.line;
      g.fillRect(0, RULER - 1, w, 1);

      // Bars: every bar, or every few when they get close; zoomed in, beats and sixteenths ("3.1.3") as on the
      // timeline's ruler, and the place at the left edge held there (../rulerMarks.ts).
      g.font = font;
      g.textBaseline = "middle";
      const { marks, held: pinned } = rulerMarks(sigs, v0, v1, w / (v1 - v0), (t) => g.measureText(t).width);
      for (const m of marks) {
        const bx = Math.round(x(m.t)) + 0.5;
        if (!m.sub) { g.fillStyle = C.panel; g.fillRect(bx, RULER, 1, h - RULER); }
        g.fillStyle = C.ctl;
        g.fillRect(bx, m.sub ? RULER / 2 : 0, 1, m.sub ? RULER / 2 : RULER);
        g.fillStyle = C.text2;
        g.fillText(m.text, bx + 4, RULER / 2);
      }
      if (pinned && pinned.t < v0) {
        const hw = g.measureText(pinned.text).width, hx = Math.min(4, (marks.length ? x(marks[0].t) : Infinity) - hw - 10);
        if (hx + hw > 0) { g.fillStyle = C.text2; g.fillText(pinned.text, hx, RULER / 2); }
      }

      // The source: dimmed outside the clip; inside, a dark wave on the clip
      // in its track color, as in the arrangement (look D, 2026-10-27).
      const xs = x(s), xe = x(e);
      const mid = (top + bottom) / 2, half = (bottom - top) / 2;
      const region = () => { g.beginPath(); g.roundRect(xs + 0.5, top + 0.5, Math.max(1, xe - xs - 1), bottom - top - 1, 2); };
      g.globalAlpha = 0.85;
      g.fillStyle = color;
      region();
      g.fill();
      g.globalAlpha = 1;
      const ink = dark(color) ? C.white : C.ink;
      if (wave && audio) {
        const pcm = audio.channels ?? [], cols = Math.round(w * dpr); // none for a file on disk: its peaks
        // A column per device pixel, on whole pixels, from only its own
        // frames: the samples once a column is narrower than a peak bin.
        const snap = (v: number) => Math.round(v * dpr) / dpr;
        for (let d = 0; d < cols; d++) {
          const px = d / dpr;
          const t0 = v0 + (d / cols) * (v1 - v0), t1 = v0 + ((d + 1) / cols) * (v1 - v0);
          const f0 = span.o + model.ticksToSrc(dc, t0 - s), f1 = span.o + model.ticksToSrc(dc, t1 - s);
          if (f1 <= 0 || f0 >= audio.frames) continue;
          let p = 0;
          if (pcm.length && f1 - f0 < wave.perPeak) {
            const e = Math.min(audio.frames, Math.max(Math.floor(f1), Math.floor(f0) + 1));
            for (const ch of pcm) for (let f = Math.max(0, Math.floor(f0)); f < e; f++) p = Math.max(p, Math.abs(ch[f]));
          } else {
            const i0 = Math.max(0, Math.floor(f0 / wave.perPeak)), i1 = Math.min(wave.peaks.length, Math.max(i0 + 1, Math.ceil(f1 / wave.perPeak)));
            for (let i = i0; i < i1; i++) p = Math.max(p, wave.peaks[i]);
          }
          const inside = px >= xs && px < xe;
          const a = snap(Math.min(1, p * (inside ? dbToGain(lineDb((f0 + f1) / 2)) : 1)) * half);
          g.globalAlpha = inside ? 0.85 : 0.35;
          g.fillStyle = inside ? ink : color;
          g.fillRect(px, snap(mid) - a, 1 / dpr, Math.max(1 / dpr, a * 2));
        }
        g.globalAlpha = 1;
      } else {
        g.fillStyle = C.text2;
        g.textAlign = "center";
        g.fillText(clip.blob ? "Loading audio…" : "No audio", (xs + xe) / 2, mid);
        g.textAlign = "left";
      }

      // The clip region's edge (its fill is under the waveform).
      g.strokeStyle = color;
      g.lineWidth = 1;
      region();
      g.stroke();

      // Fades: a dark wedge and its curve, a handle on top.
      const len = e - s;
      const [fin, fout] = fadeTicks(len);
      const curve = (x0: number, x1: number, rising: boolean, shape: FadeShape) => {
        g.beginPath();
        for (let i = 0; i <= 24; i++) {
          const u = i / 24;
          const v = fadeGain(shape, rising ? u : 1 - u);
          const px = x0 + (x1 - x0) * u, py = bottom - v * (bottom - top);
          if (i) g.lineTo(px, py); else g.moveTo(px, py);
        }
      };
      for (const [x0, x1, rising, shape] of [[xs, x(s + fin), true, fades[2]], [x(e - fout), xe, false, fades[3]]] as const) {
        if (x1 - x0 < 1) continue;
        curve(x0, x1, rising, shape);
        if (rising) { g.lineTo(x0, top); } else { g.lineTo(x1, top); }
        g.closePath();
        g.fillStyle = "rgba(0,0,0,0.55)";
        g.fill();
        curve(x0, x1, rising, shape);
        g.strokeStyle = C.white;
        g.lineWidth = 1.5;
        g.stroke();
      }
      // The fade squares and diamonds as on the timeline: small, the track's color in a 1 px dark edge (Leo 2026-10-28).
      const handle = (pts: (r: number) => [number, number][]) => {
        for (const [r, fill] of [[1, C.ink], [0.72, color]] as const) {
          g.beginPath(); pts(r).forEach(([px, py], i) => (i ? g.lineTo(px, py) : g.moveTo(px, py))); g.closePath();
          g.fillStyle = fill; g.fill();
        }
      };
      for (const hx of [x(s + fin), x(e - fout)]) handle((r) => [[hx - 3 * r, top - 3 * r], [hx + 3 * r, top - 3 * r], [hx + 3 * r, top + 3 * r], [hx - 3 * r, top + 3 * r]]);
      // Clip gain: a dashed line through its points, and its value.
      const gy = Math.round(gainY(gainDb)) + 0.5;
      g.setLineDash([4, 3]);
      g.strokeStyle = "rgba(255,255,255,0.7)";
      g.lineWidth = 1;
      g.beginPath();
      if (!gp.length) { g.moveTo(xs, gy); g.lineTo(xe, gy); } else {
        g.moveTo(xs, gainY(lineDb(span.o)));
        for (const [f] of gp) { const px = x(tickOf(f)); if (px > xs && px < xe) g.lineTo(px, gainY(lineDb(f))); }
        g.lineTo(xe, gainY(lineDb(span.o + span.n)));
      }
      g.stroke();
      g.setLineDash([]);
      const held = grab.current?.kind === "gain-pt" ? grab.current.pt : -1;
      gp.forEach(([f], i) => {
        const px = x(tickOf(f));
        if (px < xs - 0.5 || px > xe + 0.5) return;
        g.beginPath(); g.arc(px, gainY(lineDb(f)), i === held ? 5 : 4, 0, Math.PI * 2);
        g.fillStyle = C.white; g.fill();
        g.strokeStyle = "rgba(0,0,0,0.6)"; g.lineWidth = 1; g.stroke();
      });
      const label = `Gain ${gainDb > 0 ? "+" : gainDb < 0 ? "−" : ""}${Math.abs(gainDb).toFixed(1)} dB${gp.length ? ` · ${gp.length} point${gp.length === 1 ? "" : "s"}` : ""}`;
      const lw = g.measureText(label).width + 10;
      const ly = clamp(gy - 18, top + 2, bottom - 16);
      g.fillStyle = "rgba(28,28,30,0.85)";
      g.beginPath(); g.roundRect(xs + 8, ly, lw, 15, 2); g.fill();
      g.fillStyle = C.text;
      g.fillText(label, xs + 13, ly + 7.5);
      // Diamonds (over the gain label): drag up or down to bend a fade, double-click to straighten it.
      for (const [x0, x1, shape] of [[xs, x(s + fin), fades[2]], [x(e - fout), xe, fades[3]]] as const) {
        if (x1 - x0 < 20) continue;
        const [dx, dy] = diamond(x0, x1, shape, top, bottom);
        handle((r) => [[dx, dy - 4 * r], [dx + 4 * r, dy], [dx, dy + 4 * r], [dx - 4 * r, dy]]);
      }

      // S and E flags on the ruler.
      g.font = `500 ${font}`;
      for (const [fx, text, left] of [[xs, "S", true], [xe, "E", false]] as const) {
        const fw = 16;
        g.fillStyle = color;
        g.beginPath();
        g.roundRect(left ? fx : fx - fw, 4, fw, 16, left ? [0, 2, 2, 0] : [2, 0, 0, 2]);
        g.fill();
        g.fillStyle = C.ink;
        g.fillText(text, (left ? fx : fx - fw) + 4.5, 12.5);
      }
      g.font = font;

      // Warp: transients as grey ticks, markers as yellow flags with a line down.
      if (warped && map) {
        g.fillStyle = C.sel;
        if (onsets) for (const f of onsets) {
          const ox = Math.round(x(tickOf(f)));
          if (ox >= 0 && ox <= w) g.fillRect(ox, RULER, 1, 6);
        }
        const held = grab.current?.kind === "marker" ? grab.current.marker : -1;
        dc.wm.forEach((m, i) => {
          const mx = Math.round(x(tickOf(m.f))) + 0.5;
          if (mx < -10 || mx > w + 10) return;
          g.globalAlpha = i === held ? 1 : 0.75;
          g.strokeStyle = WARP; g.lineWidth = 1;
          g.beginPath(); g.moveTo(mx, RULER + 12); g.lineTo(mx, h); g.stroke();
          g.globalAlpha = 1;
          g.fillStyle = WARP;
          g.beginPath(); g.moveTo(mx - 0.5, RULER); g.lineTo(mx + 8, RULER); g.lineTo(mx + 8, RULER + 8); g.lineTo(mx + 3, RULER + 12); g.lineTo(mx - 0.5, RULER + 12);
          g.closePath(); g.fill();
        });
      }

      base.current = { key, canvas: c };
    }
    const g = el.getContext("2d")!;
    g.setTransform(1, 0, 0, 1, 0, 0);
    g.clearRect(0, 0, el.width, el.height);
    g.drawImage(base.current.canvas, 0, 0);
    g.setTransform(dpr, 0, 0, dpr, 0, 0);
    g.font = font;
    g.textBaseline = "middle";

    // My range on this clip's track, lit as in the arrangement.
    const rg = app.st.range;
    if (rg && rg.tracks.includes(clip.span.t) && rg.e > v0 && rg.s < v1) {
      const a = Math.round(x(Math.max(rg.s, v0))), b = Math.round(x(Math.min(rg.e, v1)));
      g.fillStyle = "rgba(255,255,255,0.16)";
      g.fillRect(a, RULER, b - a, h - RULER);
      g.fillStyle = "rgba(255,255,255,0.7)";
      g.fillRect(a, RULER, 1, h - RULER); g.fillRect(b - 1, RULER, 1, h - RULER);
    }
    // My playhead, and collaborators' cursors on this track.
    const ph = app.playhead();
    if (ph >= v0 && ph <= v1) { g.fillStyle = C.white; g.fillRect(Math.round(x(ph) * dpr) / dpr, RULER, 1, h - RULER); } // on device pixels: it glides
    // A Clip FX preview of this clip (./ProcessView.tsx): its part washed yellow, and a yellow line where it plays, ruler included.
    const pv = clipPreviewAt();
    if (pv && pv.clip === clip.id) {
      const f0 = model.ticksToFrames(pv.s);
      const a = x(model.framesToTicks(f0 + pv.o)), b = x(model.framesToTicks(f0 + pv.o + pv.n)), at = Math.round(x(model.framesToTicks(f0 + pv.at)));
      g.globalAlpha = 0.14; g.fillStyle = C.yellow; g.fillRect(a, RULER, b - a, h - RULER); g.globalAlpha = 1;
      g.fillStyle = C.yellow;
      g.fillRect(at, 0, 1, h);
      g.beginPath(); g.moveTo(at - 4.5, 0); g.lineTo(at + 5.5, 0); g.lineTo(at + 0.5, 7); g.fill(); // its head on the ruler, as the playhead's
    }
    const rowTrack = new Map(app.rows().map((r) => [r.key, r.trackId]));
    for (const [, p] of app.others()) {
      if (!p.cursor || rowTrack.get(p.cursor[1]) !== clip.span.t) continue;
      const t = p.cursor[0];
      if (t < v0 || t > v1) continue;
      const cx = Math.round(x(t)), c = app.personColor(p.user);
      g.fillStyle = c;
      g.fillRect(cx, RULER, 1, h - RULER);
      const name = p.user;
      const nw = g.measureText(name).width + 12;
      g.beginPath(); g.roundRect(cx + 4, RULER + 4, nw, 15, 2); g.fill();
      g.fillStyle = C.white;
      g.fillText(name, cx + 10, RULER + 11.5);
    }
  }

  // Redraw on every render, and each frame while something it shows moves.
  useEffect(() => { draw(); });
  useEffect(() => {
    let raf = 0, last = "";
    const loop = () => {
      const pv = clipPreviewAt();
      const key = `${app.playhead()}|${pv?.clip === clip.id ? Math.round(pv.at) : ""}|${JSON.stringify(app.st.range)}|${JSON.stringify(app.others().map(([, p]) => p.cursor))}|${box.current?.clientWidth}x${box.current?.clientHeight}`;
      if (key !== last) { last = key; draw(); }
      raf = requestAnimationFrame(loop);
    };
    raf = requestAnimationFrame(loop);
    return () => cancelAnimationFrame(raf);
  });

  const editable = canEdit();
  /** Fade lengths in ticks (the fade out measured back from the clip's end). */
  function fadeTicks(len: number): [number, number] {
    return [Math.min(model.srcToTicks(dc, fades[0]), len), Math.min(model.srcToTicks(dc, fades[1], span.o + span.n - fades[1]), len)];
  }
  /** The source frame under x px (the clip's own map). */
  const frameAt = (px: number) => span.o + model.ticksToSrc(dc, geom().tick(px) - span.s);
  /** The gain point under the pointer (6 px), inside the clip. */
  const gainPtAt = (px: number, py: number): number => {
    const { x, gainY } = geom();
    let best = -1, bestD = 36;
    gp.forEach(([f], i) => {
      const gx = x(tickOf(f));
      if (gx < x(s) - 0.5 || gx > x(e) + 0.5) return;
      const d = (gx - px) ** 2 + (gainY(lineDb(f)) - py) ** 2;
      if (d <= bestD) { best = i; bestD = d; }
    });
    return best;
  };
  /** A new point on the line at x px, where the line already is. */
  // The model's clip, not the prop: a click right after a drag comes before the panel draws again.
  const now = () => model.clipById(clip.id) ?? clip;
  function addGainPt(px: number) {
    const c = now();
    if (c.gp.length >= GAIN_PTS_MAX) return;
    const f = Math.round(frameAt(px));
    model.setClip(c.id, { gp: tidyGainPts([...c.gp, [f, gainLineDb(c, f) - c.gainDb]]) });
  }
  function removeGainPt(i: number) {
    model.setClip(clip.id, { gp: now().gp.filter((_, j) => j !== i) });
  }
  /** The warp marker under the pointer: its flag, or its line (3 px either side). */
  const markerAt = (px: number, py: number): number => {
    if (!warped || !map) return -1;
    const { x } = geom();
    let best = -1, bestD = Infinity;
    dc.wm.forEach((m, i) => {
      const mx = x(tickOf(m.f)), d = py >= RULER && py <= RULER + 12 ? (px >= mx - 2 && px <= mx + 9 ? 0 : Infinity) : Math.abs(px - mx);
      if (d < bestD && (py <= RULER + 12 ? d === 0 : d <= 3)) { best = i; bestD = d; }
    });
    return best;
  };
  const hitTest = (px: number, py: number): Grab | null => {
    const { x, top, bottom, gainY } = geom();
    const len = e - s;
    const [fin, fout] = fadeTicks(len);
    if (Math.abs(py - top) <= 8 && Math.abs(px - x(s + fin)) <= 8) return "fade-in";
    if (Math.abs(py - top) <= 8 && Math.abs(px - x(e - fout)) <= 8) return "fade-out";
    for (const [x0, x1, shape, k] of [[x(s), x(s + fin), fades[2], "curve-in"], [x(e - fout), x(e), fades[3], "curve-out"]] as const) {
      if (x1 - x0 < 20) continue;
      const [dx, dy] = diamond(x0, x1, shape, top, bottom);
      if (Math.abs(px - dx) <= 7 && Math.abs(py - dy) <= 7) return k;
    }
    if (py < RULER && px >= x(s) - 2 && px <= x(s) + 18) return "start";
    if (py < RULER && px >= x(e) - 18 && px <= x(e) + 2) return "end";
    if (py >= RULER && py <= RULER + 12 && markerAt(px, py) >= 0) return "marker";
    if (gainPtAt(px, py) >= 0) return "gain-pt";
    if (px >= x(s) && px <= x(e) && Math.abs(py - gainY(lineDb(frameAt(px)))) <= 5) return "gain";
    if (markerAt(px, py) >= 0) return "marker";
    return null;
  };
  /** The info bar's words for the gain line and its points. */
  const gainWords = (k: Grab | null, px: number, py: number): string => {
    const alt = isMac ? "Option" : "Alt";
    if (k === "gain-pt") {
      const p = gp[gainPtAt(px, py)];
      return p ? `Gain point ${fmtDb(lineDb(p[0]))}: drag to move it · double-click or ${alt}-click: remove it` : "";
    }
    if (k === "gain") return `Clip gain ${fmtDb(gainDb)}: click to add a point · drag up or down to move the whole line${gp.length ? "" : " · double-click: 0 dB"}`;
    const mod = isMac ? "Cmd" : "Ctrl";
    if (!k && py < RULER) return `Bar numbers: click to move the playhead · drag down to zoom in, up to zoom out${zoomed ? " · double-click: the whole clip" : ""}`;
    if (!k) return `Drag to select time on the clip · ${mod}+scroll or pinch to zoom${zoomed ? " · scroll to move along" : ""}`;
    return "";
  };
  const cursorFor = (k: Grab | null) => (k === "gain-pt" ? "move" : k === "gain" || k === "curve-in" || k === "curve-out" ? "ns-resize" : k ? "ew-resize" : "default");

  /** A marker's new beat for a pointer at tick `t`: between its neighbours, and no segment slower than 20 BPM or past 8x the tempo. */
  function markerBeat(i: number, t: number): number {
    const m0 = model.warpMap(clip)!, wm = clip.wm, m = wm[i], rate = model.rate();
    let b = m0.beat(clip.span.o) + (t - clip.span.s) / PPQ;
    const lo = Math.max(20, model.bpm() / 8) / (60 * rate), hi = Math.min(999, model.bpm() * 8) / (60 * rate); // beats per frame
    const prev = wm[i - 1], next = wm[i + 1];
    let min = -Infinity, max = Infinity;
    if (prev) { min = Math.max(prev.b + MIN_MARKER_BEATS, prev.b + (m.f - prev.f) * lo); max = Math.min(max, prev.b + (m.f - prev.f) * hi); }
    if (next) { max = Math.min(max, next.b - MIN_MARKER_BEATS, next.b - (next.f - m.f) * lo); min = Math.max(min, next.b - (next.f - m.f) * hi); }
    if (min > max) return m.b;
    b = clamp(b, min, max);
    return b;
  }
  /** Adds a marker at tick `t` (or on a transient within 8 px), without changing any timing. */
  function addMarker(t: number) {
    const m0 = model.warpMap(clip);
    if (!m0 || !audio) return;
    let f = Math.round(m0.frame(m0.beat(clip.span.o) + (t - clip.span.s) / PPQ));
    if (onsets) {
      const { x } = geom(), px = x(t);
      let best = Infinity;
      for (const o of onsets) { const d = Math.abs(x(tickOf(o)) - px); if (d < best && d <= 8) { best = d; f = o; } }
    }
    if (f <= 0 || f >= audio.frames || clip.wm.some((w) => w.f === f)) return;
    // As in Live, the first marker comes with one on the clip's start, so
    // dragging it stretches the audio between them instead of sliding all of it.
    const o = clip.span.o, start = !clip.wm.some((w) => w.f <= o) && o < f ? [{ f: o, b: m0.beat(o) }] : [];
    model.setWarpMarkers(clip.id, [...clip.wm, ...start, { f, b: m0.beat(f) }], audio.frames);
  }
  function deleteMarker(i: number) {
    model.setWarpMarkers(clip.id, clip.wm.filter((_, j) => j !== i), audio?.frames);
  }

  function onDown(ev: React.PointerEvent) {
    if (ev.button !== 0) return;
    const r = box.current!.getBoundingClientRect();
    const k = editable ? hitTest(ev.clientX - r.left, ev.clientY - r.top) : null;
    const b0 = k === "curve-in" ? bendOf(fades[2]) : k === "curve-out" ? bendOf(fades[3]) : 0;
    const px = ev.clientX - r.left, py = ev.clientY - r.top;
    // Option-click a gain point: remove it (Pro Tools).
    if (k === "gain-pt" && ev.altKey) { removeGainPt(gainPtAt(px, py)); return; }
    grab.current = k ? { kind: k, moved: false, y0: py, b0, marker: k === "marker" ? markerAt(px, py) : -1,
      pt: k === "gain-pt" ? gainPtAt(px, py) : -1, x0: px } : null;
    if (k) dragStarted(() => { grab.current = null; setDraft({}); }); // Esc: as before the drag
    (ev.target as HTMLElement).setPointerCapture(ev.pointerId);
    // The bar numbers: a click moves the playhead, a drag zooms (up and down) and moves along (sideways).
    // The waveform selects time on the clip.
    if (!k && py < RULER) {
      grab.current = { kind: "ruler", moved: false, y0: py, b0: 0, marker: -1, pt: -1, x0: px, view: [v0, v1] };
      dragStarted(() => { grab.current = null; });
    } else if (!k) {
      grab.current = { kind: "range", moved: false, y0: py, b0: 0, marker: -1, pt: -1, x0: px };
      dragStarted(() => { grab.current = null; app.act.selectRange(null); });
    }
  }

  function onMove(ev: React.PointerEvent) {
    const r = box.current!.getBoundingClientRect();
    const px = ev.clientX - r.left, py = ev.clientY - r.top;
    const gb = grab.current;
    if (!gb) {
      const k = editable ? hitTest(px, py) : null;
      cv.current!.style.cursor = k ? cursorFor(k) : py >= RULER ? "text" : "zoom-in";
      info.dom(gainWords(k, px, py));
      return;
    }
    if (gb.kind === "ruler") {
      if (!gb.moved && Math.abs(px - gb.x0) < 4 && Math.abs(py - gb.y0) < 4) return;
      gb.moved = true;
      // Down zooms in, up out (Live), around where the drag began; sideways moves the view with the pointer.
      const [a, b] = gb.view!, w = r.width;
      const k = Math.pow(2, (py - gb.y0) / RULER_ZOOM_PX), len = (b - a) / k;
      const at = a + (gb.x0 / w) * (b - a), start = at - (px / w) * len;
      view(start, start + len);
      info.drag("Zooming the clip");
      return;
    }
    if (gb.kind === "range") {
      if (!gb.moved && Math.abs(px - gb.x0) < 4) return;
      gb.moved = true;
      // Snapped, and only over the clip: the selection stays on this one clip.
      const { tick } = geom(), a = tick(gb.x0), b = tick(px);
      const rs = clamp(app.snap(Math.min(a, b), ev.shiftKey), s, e), re = clamp(app.snap(Math.max(a, b), ev.shiftKey), s, e);
      app.act.selectRange(re > rs ? { s: rs, e: re, tracks: [clip.span.t] } : null);
      info.drag(re > rs ? "Selecting time on the clip" : "");
      return;
    }
    gb.moved = true;
    const { tick, top, bottom } = geom();
    const t = tick(px), o = clip.span, oe = o.s + model.srcToTicks(clip, o.n);
    if (gb.kind === "marker") {
      const i = gb.marker, b = markerBeat(i, app.snap(t, ev.shiftKey));
      const edit = model.warpEdit(clip, clip.wm.map((m, j) => (j === i ? { f: m.f, b } : m)), audio?.frames);
      setDraft({ wm: edit.wm, span: edit.span });
    } else if (gb.kind === "fade-in" || gb.kind === "fade-out") {
      // Source frames from the clip's start to the pointer; a fade out is the rest.
      const at = clamp(model.ticksToSrc(clip, t - o.s), 0, o.n);
      const f = gb.kind === "fade-in" ? Math.min(at, o.n - fades[1]) : Math.min(o.n - at, o.n - fades[0]);
      setDraft({ fades: gb.kind === "fade-in" ? [f, fades[1], fades[2], fades[3]] : [fades[0], f, fades[2], fades[3]] });
    } else if (gb.kind === "curve-in" || gb.kind === "curve-out") {
      // Up: a fast start, down: a slow one (Shift: finer); near straight is straight.
      let v = clamp(gb.b0 - (py - gb.y0) / (ev.shiftKey ? 240 : 60), -1, 1);
      if (Math.abs(v) < 0.04) v = 0;
      const sh: FadeShape = v === 0 ? "lin" : Math.round(v * 100) / 100;
      setDraft({ fades: gb.kind === "curve-in" ? [fades[0], fades[1], sh, fades[3]] : [fades[0], fades[1], fades[2], sh] });
    } else if (gb.kind === "gain-pt") {
      // Between its neighbours in time, and anywhere on the dB scale (Shift: no snap).
      const pts = clip.gp, i = gb.pt;
      const lo = i > 0 ? pts[i - 1][0] + 1 : 0, hi = i < pts.length - 1 ? pts[i + 1][0] - 1 : audio?.frames ?? Infinity;
      const f = clamp(span.o + model.ticksToSrc(dc, app.snap(t, ev.shiftKey) - span.s), lo, hi);
      const db = GAIN_MIN + ((bottom - py) / (bottom - top)) * (GAIN_MAX - GAIN_MIN);
      const rel = Math.round((clamp(db, GAIN_MIN, GAIN_MAX) - clip.gainDb) * 10) / 10;
      setDraft({ gp: pts.map((p, j): GainPt => (j === i ? [Math.round(f), rel] : p)) });
      info.drag(`Gain point ${fmtDb(clip.gainDb + rel)}`);
    } else if (gb.kind === "gain") {
      const db = GAIN_MIN + ((bottom - py) / (bottom - top)) * (GAIN_MAX - GAIN_MIN);
      const v = Math.round(clamp(db, GAIN_MIN, GAIN_MAX) * 10) / 10;
      setDraft({ gainDb: v });
      info.drag(`Clip gain ${fmtDb(v)}${clip.gp.length ? " · the whole line moves" : ""}`);
    } else if (gb.kind === "start") {
      // As the timeline's edge trim: not before the source's first sample (PUX-65).
      const minS = o.s - model.srcToTicks(clip, o.o, 0);
      const ns = Math.min(oe - PPQ / 8, Math.max(minS, app.snap(t, ev.shiftKey)));
      const cut = model.ticksToSrc(clip, ns - o.s);
      setDraft({ span: { ...o, s: ns, o: o.o + cut, n: o.n - cut } });
    } else {
      let n = Math.max(model.ticksToSrc(clip, PPQ / 8), model.ticksToSrc(clip, app.snap(t, ev.shiftKey) - o.s));
      if (audio) n = Math.min(n, audio.frames - o.o); // not past the end of the source
      setDraft({ span: { ...o, n } });
    }
  }

  function onUp() {
    const gb = grab.current;
    grab.current = null;
    if (gb) { dragEnded(); info.drag(""); }
    if (gb?.kind === "ruler") { if (!gb.moved) app.act.locate(app.snap(geom().tick(gb.x0), false)); return; }
    if (gb?.kind === "range") { if (!gb.moved) app.act.selectRange(null); return; }
    if (gb?.kind === "gain" && !gb.moved && editable) { addGainPt(gb.x0); setDraft({}); return; }
    if (!gb?.moved || !editable) { setDraft({}); return; }
    if (draft.gp) { model.setClip(clip.id, { gp: tidyGainPts(draft.gp) }); return; }
    if (draft.wm) { model.setWarpMarkers(clip.id, draft.wm, audio?.frames); return; }
    if (draft.span) model.placeClips([{ id: clip.id, span: draft.span }]);
    if (draft.fades) model.setClip(clip.id, { fades: draft.fades });
    if (draft.gainDb !== undefined) model.setClip(clip.id, { gainDb: draft.gainDb });
  }

  function onDouble(ev: React.MouseEvent) {
    const r = box.current!.getBoundingClientRect();
    const k = editable ? hitTest(ev.clientX - r.left, ev.clientY - r.top) : null;
    // The bar numbers: the whole clip again.
    if (!k && ev.clientY - r.top < RULER) { setZoom(null); return; }
    if (k === "gain-pt") removeGainPt(gainPtAt(ev.clientX - r.left, ev.clientY - r.top));
    if (k === "gain" && !clip.gp.length) model.setClip(clip.id, { gainDb: 0 });
    if (k === "curve-in") model.setClip(clip.id, { fades: [fades[0], fades[1], "lin", fades[3]] });
    if (k === "curve-out") model.setClip(clip.id, { fades: [fades[0], fades[1], fades[2], "lin"] });
    // Live: double-click a warp marker to delete it, the waveform to add one.
    if (k === "marker") deleteMarker(markerAt(ev.clientX - r.left, ev.clientY - r.top));
    else if (!k && editable && warped && ev.clientY - r.top > RULER) addMarker(geom().tick(ev.clientX - r.left));
  }

  function onMenu(ev: React.MouseEvent) {
    ev.preventDefault();
    if (!editable) return;
    const r = box.current!.getBoundingClientRect();
    const px = ev.clientX - r.left, py = ev.clientY - r.top, t = geom().tick(px), i = markerAt(px, py), gi = gainPtAt(px, py);
    const inside = t >= s && t <= e;
    app.act.openMenu(ev.clientX, ev.clientY, [
      gi >= 0
        ? { id: "gain-delete", label: "Delete Gain Point", run: () => removeGainPt(gi) }
        : { id: "gain-add", label: "Add Gain Point", disabled: !inside, run: () => addGainPt(px) },
      { id: "gain-clear", label: "Clear Gain Points", disabled: !clip.gp.length, run: () => model.setClip(clip.id, { gp: [] }) },
      ...(warped ? ["-" as const,
        i >= 0
          ? { id: "warp-delete", label: "Delete Warp Marker", run: () => deleteMarker(i) }
          : { id: "warp-add", label: "Add Warp Marker", run: () => addMarker(t) },
        { id: "warp-straighten", label: "Clear Warp Markers", disabled: !clip.wm.length,
          run: () => model.setWarpMarkers(clip.id, [], audio?.frames) },
        { id: "warp-auto", label: "Auto-Warp", run: () => app.act.autoWarp(clip.id) }] : []),
    ]);
  }

  return (
    <div ref={box} id="clip-editor" data-view={`${Math.round(v0)}:${Math.round(v1)}`} className="flex-1 min-w-0 relative overflow-hidden bg-page">
      <canvas ref={cv} className="absolute inset-0 touch-none" aria-label={`Waveform of ${clip.name}`} role="img"
        onPointerDown={onDown} onPointerMove={onMove} onPointerUp={onUp} onPointerCancel={onUp} onDoubleClick={onDouble} onContextMenu={onMenu} />
    </div>
  );
}
