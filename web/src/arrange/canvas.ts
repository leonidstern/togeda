// Arrangement canvas on Skia CanvasKit (WebGL2, ENG-101): ruler, lanes,
// clips with waveforms, take lanes, loop, markers, playheads, collaborators'
// cursors and selections. The shell builds a Scene; this draws it and answers
// hit tests (ENG-107). Waveform paths are cached per clip and zoom, so scroll
// and playback only re-issue draws (toward ENG-105, ENG-106).
//
// For now CanvasKit is driven from TypeScript; moving the drawing into
// render.wasm (C++ against Skia) is a later step of ENG-101.

import CanvasKitInit, { type Canvas, type CanvasKit, type GrDirectContext, type Image, type Paint, type Path, type Surface, type Vertices } from "canvaskit-wasm";
import ckWasm from "canvaskit-wasm/bin/canvaskit.wasm?url";
import { traceCanvasKit } from "../traced";
import { C, solid } from "../palette";
import { SIZE } from "../ui/sizes";
import { fadeGain, PPQ, Sorted, type FadeShape } from "./model";
import { fromPcm, fromPeaks, fromReads, peakIn, rmsIn, type Levels } from "./peaks";
import { rulerMarks } from "./rulerMarks";
import { ticksPerBar as barTicks, type TempoMap } from "./tempomap";

/** As tall as the bar above the track headers (the bar size token). */
// The ruler, as in Live (Leo 2026-10-27): sections, bar numbers (drag to
// zoom), and the play strip with the loop brace (click to play from there).
export const RULER_H = SIZE.ruler;
export const MARKERS_H = 18;
export const BARS_END = MARKERS_H + 20;
/** A marker name no one typed: empty, or another DAW's default ("Untitled", "Marker 3", "Locator"). */
export const madeUpName = (name: string) => /^\s*(untitled|new)?\s*(marker|locator|cue|memory location|section)?\s*\d*\s*$/i.test(name);
const CLIP_HEAD = 15;
/** The loop corner (Logic's loop pointer): its width in the name bar, and the narrowest clip that shows it. */
const LOOP_GRAB = 17, LOOP_MIN = 48;
/** A wrapped clip name's next line, under the name bar's first (the bar grows by this much). */
const NAME_LINE = 11;
const EDGE_PX = 6;
const FADE_GRAB = 7; // px around a fade handle
/** A fade's gain at u (0..1 along it): straight, or equal power. */
/** A fade's height at u (0..1 left to right) as the engine plays it: a fade out mirrors its fade in. */
const fadeAt = (u: number, rising: boolean, shape: FadeShape) => fadeGain(shape, rising ? u : 1 - u);
/** Where the fade squares sit: just inside the top of the waveform, clear of the clip's title. */
export const handleY = (top: number) => top + 4;
/** Where a fade's curve diamond sits: halfway along it, kept clear of the title and the bottom. */
const curveMid = (a: number, b: number, top: number, bottom: number, rising: boolean, shape: FadeShape): [number, number] => {
  const y = bottom - fadeAt(0.5, rising, shape) * (bottom - top);
  return [(a + b) / 2, Math.max(top + 6, Math.min(bottom - 6, y))];
};

/**
 * `over`: an automation lane drawn on its track's own row (Live's and Logic's A, Leo 2026-10-29): same y and
 * height as the track, so showing automation changes no track's height; it comes after the track in `rows`.
 */
export type Row = { key: string; kind: "track" | "lane" | "master" | "auto" | "picture" | "tempo" | "plan"; trackId: string; laneId?: string; y: number; h: number; color: string;
  over?: boolean };
/**
 * An automation lane row (./automation.ts): points at a tick and a height
 * (0 bottom, 1 top), the selected ones, a time selection, and Off lanes
 * dimmed. `rec`: a pass is being recorded on it (drawn red).
 */
export type AutoDraw = { row: number; read: boolean; color: string; pts: { id: string; tick: number; f: number }[]; base: number;
  sel: Set<string>; range: { s: number; e: number } | null; rec: boolean; hover: string | null; hoverLine?: boolean };
/** The drawing area inside an automation row: points sit between these. On its track, under the clips' name bars (they still move the clips). */
export const autoBox = (r: { y: number; h: number; over?: boolean }) => ({ top: r.y + (r.over ? 3 + CLIP_HEAD + 3 : 6), bottom: r.y + r.h - 6 });
/**
 * The tempo track (./tempoEdit.ts): tempo changes (a step jumps, a ramp
 * glides from the change before), drawn between `lo` and `hi` BPM, and the
 * time signatures in a strip above them.
 */
export type TempoDraw = { row: number; lo: number; hi: number; bpm0: number;
  pts: { id: string; tick: number; bpm: number; ramp: boolean }[];
  sigs: { id: string; tick: number; label: string }[];
  sel: string | null; hover: string | null; label: (bpm: number) => string };
/**
 * The Plan row (./planEdit.ts, ./plan.ts): sections with their vibe words along the top, the marks written on
 * phrase lines under them (orange "not heard" when the mix missed one), the tension line (with what the mix did
 * dashed), locked bars and what an agent works on now. Ticks throughout.
 */
export type PlanDraw = { row: number;
  sections: { s: number; e: number; name: string; vibe: string }[];
  marks: { tick: number; text: string; miss: boolean }[];
  line: [number, number][]; pts: { i: number; tick: number; level: number }[]; heard: [number, number][] | null;
  /** The line's look apart from automation (preview of 1c recs 1-3): Claude's color. */
  look: { color: string };
  /** The project changed since the mix was heard: the heard line hides until the mix is heard again (Leo 2026-11-30, "go b"). */
  stale: boolean;
  locks: { s: number; e: number }[];
  work: { s: number; e: number; color: string; label: string; land: number | null }[];
  phraseTicks: number[]; sel: { s: number; e: number } | null; hover: number | null; drag: number | null };
/** The Plan row's parts: sections strip, marks strip, then the tension line. */
/** A mark's pin: a square this many px on the marks strip (planEdit's click finds it by the same size). */
export const PIN = 7;
export const planBox = (r: { y: number; h: number }) => ({ secs: r.y + 25, marks: r.y + 39, top: r.y + 45, bottom: r.y + r.h - 5 });
/** The tempo track's line area, under its signature strip. */
export const tempoBox = (r: { y: number; h: number }) => ({ top: r.y + 20, bottom: r.y + r.h - 6 });
export type DrawClip = {
  key: string; clipId: string; row: number; s: number; e: number; name: string; color: string;
  muted: boolean; pending: boolean;
  /** Audio overview for the waveform: peaks, frames per peak, and the source frame at `s`. */
  wave: { peaks: Float32Array; perPeak: number; frameAtS: number; framesPerTick: number; gain: number;
    /** The samples, once decoded: zoomed in past the overview, the waveform is drawn from them as a line. */
    pcm?: Float32Array[];
    /** A file that plays from disk: `pcm` is only the part from this source frame (the part on screen, zoomed in). */
    pcmFrom?: number;
    /** A file that plays from disk: reads its samples a slice at a time, for the loudness inside the peaks. */
    read?: { frames: number; channels: number; at: (start: number, frames: number) => Promise<Float32Array[] | null> };
    /** A clip with warp markers: the source frame `ticks` after `s`, and a text that changes with the map. */
    warped?: { at: (ticks: number) => number; sig: string };
    /** A clip gain line with points: its gain over `gain` at a source frame, a text that changes with it, and its points (tick, dB). */
    line?: { at: (frame: number) => number; sig: string; pts: [number, number][] } } | null;
  ring: string | null; tag: { text: string; color: string } | null;
  /** Selected by me: drawn in Live's light blue below the name bar, no border (Leo 2026-10-28). */
  sel?: boolean;
  dim?: boolean;                                   // take-lane clip
  highlights?: { s: number; e: number; label: string }[]; // used parts of a take lane
  editable: boolean;                               // comp pieces are not dragged
  /**
   * The clip's audio isn't in this browser yet (Leo's pick A, 2026-10-28): the
   * clip is drawn faint and fills with its color as the audio downloads
   * (`done` 0..1, null while it hasn't started); `text` says so in the name bar.
   */
  loading?: { done: number | null; text: string };
  /** It plays a quick copy until its original is here: the name bar says so (quick-copy marker pick 1, Leo 2026-11-10). */
  quick?: boolean;
  /** A MIDI clip linked to others (Clip Aliases, pick 69): the name bar says "Alias". */
  alias?: boolean;
  /** Sounds an agent offered for it (offers.ts): the name bar says which plays, "2 of 4". */
  offers?: string;
  /** Logic's loop pointer: the name bar's right corner drags out repeats (main.tsx loopClip). */
  loop?: boolean;
  /** A MIDI clip's notes in timeline ticks, drawn as short bars from its lowest to its highest pitch, as strong as their velocity. */
  notes?: { s: number; e: number; p: number; v: number }[];
  /** Where a MIDI clip's loop starts over, in timeline ticks (marked with a dotted line). */
  repeats?: number[];
  /** Set by drawing: the name bar's height, taller when the name wraps (the hit test's move zone). */
  head?: number;
  top?: boolean;                                   // being dragged: drawn over the others (N3)
  /** Fade lengths in ticks and shapes; `handles` when the clip is hovered or selected (as Live). */
  /** xin, xout: that edge is a crossfade, drawn with Scene.xfades; only the fade-in's square shows (it sets the part after the edit). */
  fade?: { fin: number; fout: number; inShape: FadeShape; outShape: FadeShape; handles: boolean; xin?: boolean; xout?: boolean };
};
export type Scene = {
  rows: Row[]; clips: DrawClip[];
  ticksPerBeat: number; ticksPerBar: number;
  /** For the song time on the ruler at the deepest zooms. */
  bpm: number;
  /** The tempo map: the grid and bar numbers follow its signatures, the song time its tempo. */
  map?: TempoMap;
  /** Sections; `color` a track color's hex when one was picked (Pro Tools' marker colors). */
  markers: { tick: number; name: string; time?: boolean; color?: string }[];
  loop: { on: boolean; s: number; e: number };
  /** The loop is on but waits while a launched Session clip plays (main.tsx applyLoop): drawn as off, and says so. */
  loopWait?: boolean;
  playhead: number;
  others: { tick: number; color: string; initial: string }[];
  /** Dropouts heard while playing (./dropouts.ts): marked in the play strip, as Ardour marks xruns. */
  drops?: { tick: number }[];
  cursors: { tick: number; y: number; color: string; name: string }[];
  ghosts: { row: number; s: number; e: number; color: string }[];
  accent: string;
  dropRow: number | null;
  /** Moving a track: the y of the 1 px line where it will go, across the lanes as in the headers. */
  trackDrop?: number | null;
  /** The selected tracks' row keys: their lanes are lit too, so S, M, U and Duplicate Track's target shows (I2). */
  selectedRows?: string[];
  /** While moving or trimming (C3): a line at the edge that snaps and a tag with where it is. */
  guide: { tick: number; row: number; text: string } | null;
  /** Ardour's snapped cursor: a faint line where a click under the pointer lands on the grid. */
  snapLine?: number | null;
  /** A take being recorded: drawn from where it started to the playhead (F4). */
  /** The take being recorded: where it started, and the loop (ticks) when it loop records. */
  recording: { row: number; s: number; loop: { s: number; e: number } | null } | null;
  auto: AutoDraw[];
  tempo?: TempoDraw | null;
  plan?: PlanDraw | null;
  picture: PictureDraw | null;
  rulerTc: RulerTc | null;
  /** A Clip FX preview (ui/ProcessView.tsx): the part of the clip it loops (ticks), its row, and where it plays now. */
  preview?: { row: number; s: number; e: number; tick: number } | null;
  /** My range selection: ticks and the rows it covers. */
  range?: { s: number; e: number; rows: number[] } | null;
  /** Crossfades where clips meet (model.ts Clip.xf), in ticks. */
  xfades?: { row: number; s: number; e: number; lin: boolean }[];
  /** Strip Silence's preview, in ticks: what goes (dark) and what stays (outlined). */
  strip?: { row: number; s: number; e: number; keep: boolean }[];
  /** Quantize Audio's preview: the cuts on these rows and where each goes (quantize.ts). */
  quant?: { rows: number[]; moves: { from: number; to: number }[] } | null;
};
/**
 * The picture track's lane (video design A): the filmstrip from the first
 * frame (`s`) to the last (`e`), cut marks, and a line of text when the
 * video isn't linked here. `thumb` gives the picture at a tick, or null
 * while it is being made.
 */
export type PictureDraw = {
  row: number; s: number; e: number; cuts: number[]; aspect: number; text: string | null;
  /** `w` x `h`: the tile's size in device pixels, which the picture is made at. */
  thumb: (tick: number, w: number, h: number) => ImageBitmap | null;
};
/** Timecode labels for the ruler's play strip, between t0 and t1, at least `minTicks` apart. */
export type RulerTc = (t0: number, t1: number, minTicks: number) => { tick: number; label: string }[];
/** `focusX`: the pointer's x over the timeline, where waveforms sharpen first after a zoom. */
export type View = { pxPerTick: number; scrollTick: number; scrollY: number; width: number; height: number; pin?: Pin; focusX?: number };
/**
 * Main's rows when they stay at the bottom of the view (Leo 2026-10-28: with
 * more tracks than fit, Main stays on screen): the rows from content y `y` on
 * draw `shift` px higher (shift < 0), over the tracks scrolling behind them.
 */
export type Pin = { y: number; shift: number };
export const pinShift = (v: View, y: number) => (v.pin && y >= v.pin.y ? v.pin.shift : 0);
/** Where a row's top is on screen. */
export const rowTop = (v: View, r: { y: number }) => RULER_H + r.y + pinShift(v, r.y) - v.scrollY;
/** The content y under screen y: in Main's band at the bottom, Main's rows. */
export const contentY = (v: View, y: number) => {
  const ly = y - RULER_H + v.scrollY;
  return v.pin && ly >= v.pin.y + v.pin.shift ? ly - v.pin.shift : ly;
};
export type Hit =
  | { area: "markers" | "bars" | "play"; tick: number }
  | { area: "lane"; tick: number; row: number | null; clip: DrawClip | null; part: "body" | "select" | "left" | "right" | "loop" | "fade-in" | "fade-out" | "curve-in" | "curve-out" | null };

// Zoomed out the shapes are meshes of whole-pixel columns: no path to fill on
// the GPU each frame (stress X5: 30 tracks scrolled at 6–10 fps).
type Shape = Path | Vertices | null;

/** Where a sample counts as clipped (Ardour's default clip level, −0.1 dBFS): its peaks are drawn red. */
const CLIP_LEVEL = 0.9886;
/** A peak rim thinner than this (px) round the loudness isn't drawn: the loudness fills to the peak. */
const RIM_PX = 4;

/** Lanczos taps either side: enough for the curve to read true, cheap per point. */
const TAPS = 8;
const sinc = (x: number) => (x === 0 ? 1 : Math.sin(Math.PI * x) / (Math.PI * x));
/**
 * The audio between samples as it plays back (band-limited, Lanczos-windowed
 * sinc), not straight lines: it shows peaks that fall between two samples.
 */
// The loop's length on its brace: whole bars in words, otherwise bars.beats.sixteenths as in the toolbar's Length.
function loopLabel(scene: Scene): string {
  const { s, e } = scene.loop, m = scene.map;
  const tb = m ? m.ticksPerBarAt(s) : scene.ticksPerBar, tq = m ? m.beatTicksAt(s) : scene.ticksPerBeat;
  const b0 = m ? m.barAt(s) : s / tb, b1 = m ? m.barAt(e) : e / tb;
  const whole = (b: number) => Math.abs(b - Math.round(b)) < 1e-6;
  if (whole(b0) && whole(b1)) { const n = Math.round(b1 - b0); return `${n} bar${n === 1 ? "" : "s"}`; }
  const len = e - s, bars = Math.floor(len / tb), beats = Math.floor((len % tb) / tq), six = Math.round((len % tq) / (tq / 4));
  return `${bars}.${beats}.${six}`;
}

function sampleAt(data: Float32Array, t: number): number {
  const k0 = Math.floor(t);
  let v = 0;
  for (let k = k0 - TAPS + 1; k <= k0 + TAPS; k++) {
    if (k < 0 || k >= data.length) continue;
    const d = t - k;
    v += data[k] * sinc(d) * sinc(d / TAPS);
  }
  return v;
}
// A file's waveform levels (./peaks.ts), by its overview: from the overview
// alone at first, then from the samples once they are in (null while those
// are being read). Kept by overview, so the engine taking over the samples
// (a new array) doesn't make them again.
const peakLevels = new WeakMap<Float32Array, Levels>();
const pcmLevels = new WeakMap<Float32Array, Levels | null>();
// A number per file (its overview), for the keys of shapes that copies share.
const srcIds = new WeakMap<Float32Array, number>();
let nextSrc = 1;
const srcId = (a: Float32Array) => { let id = srcIds.get(a); if (!id) srcIds.set(a, (id = nextSrc++)); return id; };

/**
 * A waveform shape built for one zoom (`px`) and window (`a0`..`a1`, px from
 * the clip's start). Clips that show the same part of a file the same way
 * (copies, repeats) share one, as Ardour does: `refs` counts them. `hard`
 * must match for a shape to stand in for a clip at another zoom.
 *
 * `o`: the x (px from the clip's start) the shapes are built from. Zoomed in
 * on a long clip, x reaches hundreds of millions of px, past what the GPU's
 * 32-bit floats hold: the waveform fell apart or vanished (Leo 2026-10-28,
 * "zoomed too far and all waves gone"). Shapes are built near 0 and drawn at o.
 */
type WaveEntry = { key: string; hard: string; a0: number; a1: number; px: number; outer: Shape; inner: Shape; line: boolean; o: number;
  refs: number; pts: number; drawn: boolean; dense: boolean; parts: LinePart[]; hot: Vertices | null; mids: number[] };
/** The sample line in pieces of about 512 px, so a frame draws only the pieces on screen. */
type LinePart = { x0: number; x1: number; outer: Vertices | null; inner: Path | Vertices | null };
const PART_PX = 512;
const deleteWave = (e: WaveEntry) => { e.outer?.delete(); e.inner?.delete(); e.hot?.delete(); for (const q of e.parts) { q.outer?.delete(); q.inner?.delete(); } };
/** Time a frame may spend building waveforms; the rest catch up over the next frames, nearest the pointer first. */
const BUILD_MS = 4;
/** The panels' font stack (theme.css --font-sans). */
const SANS = `-apple-system, BlinkMacSystemFont, "SF Pro Text", Inter, sans-serif`;
type Font = { size: number };

/** A fill dark enough that its title needs light text (indigo velvet). */
export const dark = (c: string) => {
  const n = parseInt(solid(c).slice(1, 7), 16), lin = (v: number) => ((v /= 255) <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4);
  return 0.2126 * lin(n >> 16) + 0.7152 * lin((n >> 8) & 255) + 0.0722 * lin(n & 255) < 0.18;
};
/** `c` mixed with `t` of `over` (both #rrggbb), made once per color. */
const mixed = new Map<string, string>();
const mix = (c: string, over: string, t: number) => {
  const k = `${c}${over}${t}`;
  let v = mixed.get(k);
  if (!v) {
    const a = parseInt(solid(c).slice(1, 7), 16), b = parseInt(solid(over).slice(1, 7), 16);
    const ch = (s: number) => Math.round(((a >> s) & 255) * (1 - t) + ((b >> s) & 255) * t);
    mixed.set(k, (v = `#${((ch(16) << 16) | (ch(8) << 8) | ch(0)).toString(16).padStart(6, "0")}`));
  }
  return v;
};
/** A MIDI clip's body: its track color darkened toward the lane (the darkest colors keep more of themselves). */
export const midiBody = (color: string) => mix(color, C.track, dark(color) ? 0.45 : 0.7);
/** A MIDI clip's notes: its track color, lightened (more for the darkest colors, so they read on their body). */
export const midiNote = (color: string) => mix(color, C.white, dark(color) ? 0.45 : 0.15);
// Colors are made once: a frame sets about a thousand of them.
const colors = new Map<string, Float32Array>();
const hex = (ck: CanvasKit, c: string, a = 1) => {
  const k = `${c}${a}`;
  let v = colors.get(k);
  if (!v) {
    if (colors.size > 4000) colors.clear();
    // A soft token (design/tokens.json) reads "rgb(255 255 255 / 60%)": its opacity multiplies `a`.
    const soft = c.startsWith("rgb") ? c.match(/[\d.]+/g)!.map(Number) : null;
    const n = soft ? (soft[0] << 16) | (soft[1] << 8) | soft[2] : parseInt(c.slice(1), 16);
    const sa = soft && soft.length > 3 ? soft[3] / (/%/.test(c) ? 100 : 1) : 1;
    colors.set(k, (v = ck.Color((n >> 16) & 255, (n >> 8) & 255, n & 255, a * sa)));
  }
  return v;
};

let ckLoad: Promise<CanvasKit> | null = null;
/**
 * CanvasKit and the panels' font, loaded once: main.tsx starts it at the page's start, beside the project's own
 * loading, and ArrangeCanvas.create waits for it. The font first, so the first frame's text isn't made in a
 * stand-in (Inter loads where there's no SF Pro).
 */
export function loadCanvasKit(): Promise<CanvasKit> {
  return (ckLoad ??= Promise.all([CanvasKitInit({ locateFile: () => ckWasm }), document.fonts.load(`500 10px ${SANS}`).catch(() => {})])
    .then(([ck]) => ck, (e: unknown) => { ckLoad = null; throw e; }));
}

export class ArrangeCanvas {
  private surface: Surface | null = null;
  /** One GL context for the canvas's life; each resize makes only a new surface. */
  private gr: GrDirectContext | null = null;
  private noGl = false;
  private paint: Paint;
  /** Clip names on take lanes, and the rest of the timeline's text. */
  private font: Font = { size: 11 };
  private smallFont: Font = { size: 10 };
  private waves = new Map<string, WaveEntry>();
  /** The shape each clip drew last (its key), and the frame it was last on screen. */
  private lastOf = new Map<string, { key: string; seen: number }>();
  private frameNo = 0;
  /** Build time left in this frame (ms), and whether a clip was left with a stretched shape. */
  private budget = 0;
  private deferred = false;
  /** What a new sample-line path costs on its first draw, per point (ms, measured as they draw). */
  private lineMsPerPt = 0.0005;
  // While the zoom changes, waveforms are stretched from their last build and
  // rebuilt once it settles (S5: rebuilding every path each frame of a zoom).
  private zoomPx = 0;
  private zoomAt = 0;
  private settle: number | null = null;
  /** Asked for a redraw once a zoom has settled. */
  onSettled: () => void = () => {};
  private dpr = 1;
  private constructor(private ck: CanvasKit, private el: HTMLCanvasElement) {
    this.paint = new ck.Paint();
    this.paint.setAntiAlias(true);
  }

  static async create(el: HTMLCanvasElement): Promise<ArrangeCanvas> {
    const ck = await loadCanvasKit();
    traceCanvasKit(ck);
    const cv = new ArrangeCanvas(ck, el);
    document.fonts.addEventListener("loadingdone", () => { cv.fontsChanged(); cv.onSettled(); });
    return cv;
  }

  resize(width: number, height: number) {
    this.dpr = window.devicePixelRatio || 1;
    this.el.width = Math.round(width * this.dpr);
    this.el.height = Math.round(height * this.dpr);
    this.el.style.width = `${width}px`;
    this.el.style.height = `${height}px`;
    this.surface?.delete();
    this.surface = null;
    if (!this.gr && !this.noGl) {
      const gl = this.ck.GetWebGLContext(this.el);
      this.gr = gl ? this.ck.MakeWebGLContext(gl) : null;
      this.noGl = !this.gr;
    }
    this.surface = (this.gr && this.ck.MakeOnScreenGLSurface(this.gr, this.el.width, this.el.height, this.ck.ColorSpace.SRGB))
      ?? this.ck.MakeSWCanvasSurface(this.el);
  }

  // ---------- Hit testing (ENG-107) ----------

  /**
   * What is under the pointer. With automation shown on a track (Row.over) the lane takes the row, except a
   * clip's name bar, which still moves and trims the clip (Live); `clips` skips the lane (drops, comments).
   */
  hit(scene: Scene, view: View, x: number, y: number, clips = false): Hit {
    const h = this.hitRow(scene, view, x, y);
    if (clips || h.area !== "lane" || h.row === null) return h;
    const r = scene.rows[h.row];
    if (r.kind !== "track" && r.kind !== "master") return h;
    const over = scene.rows.findIndex((o, i) => i > h.row! && o.over && o.trackId === r.trackId);
    if (over < 0) return h;
    if (h.clip && y < rowTop(view, r) + 3 + (h.clip.head ?? CLIP_HEAD) && h.part !== "select") return h;
    return { area: "lane", tick: h.tick, row: over, clip: null, part: null };
  }

  private hitRow(scene: Scene, view: View, x: number, y: number): Hit {
    const tick = view.scrollTick + x / view.pxPerTick;
    if (y < MARKERS_H) return { area: "markers", tick };
    if (y < BARS_END) return { area: "bars", tick };
    if (y < RULER_H) return { area: "play", tick };
    const ly = contentY(view, y);
    const row = scene.rows.findIndex((r) => ly >= r.y && ly < r.y + r.h);
    if (row < 0) return { area: "lane", tick, row: null, clip: null, part: null };
    // Topmost first: later clips draw on top. Only this row's clips at this tick (rowClips).
    const at = this.rowClips(scene)[row]?.touching(tick, tick) ?? [];
    for (let k = at.length - 1; k >= 0; k--) {
      const c = scene.clips[at[k]];
      if (c.row !== row || tick < c.s || tick > c.e) continue;
      const x0 = (c.s - view.scrollTick) * view.pxPerTick, x1 = (c.e - view.scrollTick) * view.pxPerTick;
      const w = x1 - x0;
      // Fade handles sit on the top corners of the waveform and win over the edges.
      if (c.fade?.handles) {
        const top = rowTop(view, scene.rows[row]) + 3 + CLIP_HEAD;
        const near = (hx: number) => Math.abs(x - hx) <= FADE_GRAB && Math.abs(y - handleY(top)) <= FADE_GRAB;
        if (near(x0 + c.fade.fin * view.pxPerTick)) return { area: "lane", tick, row, clip: c, part: "fade-in" };
        if (!c.fade.xout && near(x1 - c.fade.fout * view.pxPerTick)) return { area: "lane", tick, row, clip: c, part: "fade-out" };
        // The curve's diamond, in the middle of each fade.
        const bottom = rowTop(view, scene.rows[row]) + scene.rows[row].h - 3;
        for (const [a, b, rising, shape, part] of [[x0, x0 + c.fade.fin * view.pxPerTick, true, c.fade.inShape, "curve-in"], [x1 - c.fade.fout * view.pxPerTick, x1, false, c.fade.outShape, "curve-out"]] as const) {
          if (b - a < 16 || (rising ? c.fade.xin : c.fade.xout)) continue; // a crossfade is always equal power
          const [dx, dy] = curveMid(a, b, top, bottom, rising, shape);
          if (Math.abs(x - dx) <= FADE_GRAB && Math.abs(y - dy) <= FADE_GRAB) return { area: "lane", tick, row, clip: c, part };
        }
      }
      const edge = Math.min(EDGE_PX, w / 4);
      // As in Live (Leo 2026-10-28, "make dragging clip on header and selecting on other zone"):
      // the clip's title bar moves it, the rest of it selects time. On a take lane too (Leo 2026-11-08,
      // "make takes like in live/protools"), where the selected time is what Copy to Main copies.
      const r = scene.rows[row], top = rowTop(view, r) + 3;
      if (c.loop && r.kind === "track" && w >= LOOP_MIN && y < top + CLIP_HEAD && x1 - x < LOOP_GRAB) return { area: "lane", tick, row, clip: c, part: "loop" };
      const part = x - x0 < edge ? "left" : x1 - x < edge ? "right" : (r.kind === "track" || r.kind === "lane") && y >= top + (c.head ?? CLIP_HEAD) ? "select" : "body";
      return { area: "lane", tick, row, clip: c, part };
    }
    return { area: "lane", tick, row, clip: null, part: null };
  }

  /**
   * Each row's clips (their places in scene.clips), sorted by time with the
   * latest end so far (model.ts Sorted): drawing, building waveforms and hit tests
   * visit only the clips on screen or under the pointer, not every clip of
   * the song. Made once per scene; in scene order, so the topmost stays last.
   */
  private byRow = new WeakMap<DrawClip[], (Sorted<number> | undefined)[]>();
  private rowClips(scene: Scene): (Sorted<number> | undefined)[] {
    let r = this.byRow.get(scene.clips);
    if (r) return r;
    const lists: number[][] = [];
    scene.clips.forEach((c, i) => (lists[c.row] ??= []).push(i));
    r = Array.from(lists, (l) => l && new Sorted(l, (i) => scene.clips[i].s, (i) => scene.clips[i].e));
    this.byRow.set(scene.clips, r);
    return r;
  }
  /** The clips (places in scene.clips, in order) on rows that `rowShown` lets through, between ticks t0 and t1. */
  private clipsIn(scene: Scene, t0: number, t1: number, rowShown: (r: Row) => boolean): number[] {
    const by = this.rowClips(scene), out: number[] = [];
    for (let i = 0; i < by.length; i++) {
      const r = scene.rows[i], l = by[i];
      if (l && r && rowShown(r)) for (const k of l.touching(t0, t1)) out.push(k);
    }
    return out.sort((a, b) => a - b);
  }

  // ---------- Drawing ----------

  draw(scene: Scene, view: View) {
    const s = this.surface;
    if (!s) return;
    if (view.pxPerTick !== this.zoomPx) { this.zoomPx = view.pxPerTick; this.zoomAt = performance.now(); }
    this.frameNo++;
    this.deferred = false;
    this.planWaves(scene, view);
    const c = s.getCanvas();
    c.save();
    c.scale(this.dpr, this.dpr);
    c.clear(hex(this.ck, C.arrange));
    this.makeGrid(scene, view);
    const pin = view.pin;
    if (pin) {
      // The tracks above Main's band, then Main's rows in it, drawn as if scrolled to them.
      const band = RULER_H + pin.y + pin.shift - view.scrollY;
      this.drawLanes(c, scene, { ...view, pin: undefined }, band);
      this.drawLanes(c, scene, { ...view, pin: undefined, scrollY: view.scrollY - pin.shift }, view.height, band);
      this.paint.setStyle(this.ck.PaintStyle.Fill);
      this.paint.setColor(hex(this.ck, C.ink));
      c.drawRect(this.ck.XYWHRect(0, band - 1, view.width, 1), this.paint);
    } else this.drawLanes(c, scene, view);
    this.drawRuler(c, scene, view);
    this.drawPlanLocks(c, scene, view);
    this.drawOverlay(c, scene, view);
    c.restore();
    s.flush();
    // Shapes of clips off screen for about ten seconds go (deleted clips, far away parts).
    if (this.frameNo % 120 === 0)
      for (const [k, v] of this.lastOf) if (this.frameNo - v.seen > 600) { this.lastOf.delete(k); this.release(v.key); }
    if (this.deferred) this.onSettled(); // the stretched ones catch up in the next frames
  }

  private x(view: View, tick: number) { return (tick - view.scrollTick) * view.pxPerTick; }

  // The grid step for one signature: minor in ticks, major in bars.
  private gridStep(tpb: number, beat: number, view: View): { minor: number; majorBars: number } {
    const barPx = tpb * view.pxPerTick;
    if (barPx < 24) return { minor: tpb * 4, majorBars: 16 };
    if (barPx < 60) return { minor: tpb, majorBars: 4 };
    if (beat * view.pxPerTick < 40) return { minor: beat, majorBars: 1 };
    return { minor: beat / 4, majorBars: 1 };
  }
  /** The grid's lines in view, each signature counted in its own bars (a 7/8 bar after 4/4 ones starts a new grid). */
  private grid: { t: number; major: boolean; bar: boolean }[] = [];
  private rec = { s: -1, pass: 1, last: 0 };
  private finest = PPQ;
  private makeGrid(scene: Scene, view: View) {
    const t0 = view.scrollTick, t1 = view.scrollTick + view.width / view.pxPerTick;
    const segs = scene.map?.sigStarts() ?? [{ bar: 0, tick: 0, n: 0, d: 0 }];
    const out: { t: number; major: boolean; bar: boolean }[] = [];
    let finest = Infinity;
    segs.forEach((sg, i) => {
      const end = i + 1 < segs.length ? segs[i + 1].tick : Infinity;
      if (end <= t0 || (i > 0 && sg.tick > t1)) return;
      const tpb = scene.map ? barTicks(sg.n, sg.d) : scene.ticksPerBar, beat = scene.map ? (PPQ * 4) / sg.d : scene.ticksPerBeat;
      const { minor, majorBars } = this.gridStep(tpb, beat, view);
      finest = Math.min(finest, minor);
      const from = i === 0 ? t0 : Math.max(t0, sg.tick);
      for (let t = sg.tick + Math.floor((from - sg.tick) / minor) * minor; t < end && t <= t1; t += minor) {
        const into = (t - sg.tick) / tpb, bar = Math.abs(into - Math.round(into)) < 1e-6;
        out.push({ t, bar, major: bar && (sg.bar + Math.round(into)) % majorBars === 0 });
      }
    });
    this.grid = out;
    this.finest = Number.isFinite(finest) ? finest : PPQ;
  }

  /** The rows, clips and lane marks between screen y `from` and `to`. */
  private drawLanes(c: Canvas, scene: Scene, view: View, to = view.height, from = RULER_H) {
    const ck = this.ck, p = this.paint;
    const top = RULER_H, w = view.width;
    c.save();
    c.clipRect(ck.LTRBRect(0, from, w, to), ck.ClipOp.Intersect, false);
    c.translate(0, top - view.scrollY);
    const visibleTop = view.scrollY, visibleBottom = view.scrollY + view.height - top;
    const range = scene.range && scene.range.e > scene.range.s ? scene.range : null;

    // The rows, then the grid's lines once across each run of rows that touch
    // and share a color (a line per row and grid line was a thousand draws a
    // frame), then ranges and the rows' bottom lines over them.
    const shown: [number, Row, boolean][] = [];
    p.setStyle(ck.PaintStyle.Fill);
    for (const [i, r] of scene.rows.entries()) {
      if (r.y + r.h < visibleTop || r.y > visibleBottom || r.over) continue; // a lane on its track draws over the clips
      const sel = r.kind !== "lane" && r.kind !== "auto" && r.kind !== "tempo" && r.kind !== "plan" && !!scene.selectedRows?.includes(r.key);
      p.setColor(hex(ck, r.kind === "lane" || r.kind === "auto" || r.kind === "tempo" || r.kind === "plan" ? C.lane : sel ? C.selected : r.kind === "master" ? C.main : C.track));
      c.drawRect(ck.XYWHRect(0, r.y, w, r.h), p);
      shown.push([i, r, sel]);
    }
    for (let j = 0; j < shown.length;) {
      const sel = shown[j][2], y0 = shown[j][1].y;
      let k = j + 1;
      while (k < shown.length && shown[k][2] === sel && shown[k][1].y === shown[k - 1][1].y + shown[k - 1][1].h) k++;
      const y1 = shown[k - 1][1].y + shown[k - 1][1].h;
      for (const g of this.grid) {
        const x = Math.round(this.x(view, g.t)) + 0.5;
        p.setColor(hex(ck, sel ? (g.major ? C.selBar : C.selBeat) : g.major ? C.bar : C.beat));
        c.drawRect(ck.XYWHRect(x, y0, 1, y1 - y0), p);
      }
      j = k;
    }
    for (const [i, r] of shown) {
      // My range: Live's light blue with the grid showing through, under the clips.
      if (range && range.rows.includes(i)) this.drawSelTime(c, range.s, range.e, r.y, r.y + r.h - 1, view);
      p.setColor(hex(ck, r.kind === "lane" || r.kind === "auto" || r.kind === "tempo" ? C.main : C.line)); // the Plan row: a track's line (Leo 2026-11-30)
      c.drawRect(ck.XYWHRect(0, r.y + r.h - 1, w, 1), p);
    }
    // Space under the last row.
    const last = scene.rows[scene.rows.length - 1];
    const below = last ? last.y + last.h : 0;
    // A drop below the tracks (a new track) shows as every drop mark does: 1 px of the app's blue; on a
    // track the ghost clip says where it lands, so the row isn't filled (Leo 2026-10-28, "unify them").
    if (scene.dropRow === scene.rows.length) {
      p.setColor(hex(ck, C.accent));
      c.drawRect(ck.XYWHRect(0, below, w, 1), p);
    }

    if (scene.picture) this.drawPicture(c, scene.picture, scene.rows[scene.picture.row], view);

    // Dragged clips last, so they show over what they would cover (N3). Only the rows and times on screen.
    const t0 = view.scrollTick - 1, t1 = view.scrollTick + w / view.pxPerTick + 1; // a tick to spare: the pixel test below decides
    const inView = this.clipsIn(scene, t0, t1, (r) => !(r.y + r.h < visibleTop || r.y > visibleBottom)).map((i) => scene.clips[i]);
    for (const clip of inView.some((c) => c.top) ? [...inView.filter((c) => !c.top), ...inView.filter((c) => c.top)] : inView) {
      const r = scene.rows[clip.row];
      if (!r || r.y + r.h < visibleTop || r.y > visibleBottom) continue;
      const x0 = this.x(view, clip.s), x1 = this.x(view, clip.e);
      if (x1 < 0 || x0 > w) continue;
      // With a range, only the part of a clip inside it is lit (Live); otherwise a selected clip is, whole.
      const sel = range ? (range.rows.includes(clip.row) && range.s < clip.e && range.e > clip.s ? { s: Math.max(range.s, clip.s), e: Math.min(range.e, clip.e) } : null)
        : clip.sel ? { s: clip.s, e: clip.e } : null;
      this.drawClip(c, clip, r, x0, x1, view, sel);
    }
    for (const g of scene.ghosts) {
      // Past the last row: a drop that makes a new track.
      const r = scene.rows[g.row] ?? (g.row === scene.rows.length ? { y: below, h: 64 } : null);
      if (!r) continue;
      p.setStyle(ck.PaintStyle.Stroke);
      p.setStrokeWidth(1);
      p.setColor(hex(ck, g.color));
      const dash = ck.PathEffect.MakeDash([6, 4]);
      p.setPathEffect(dash);
      c.drawRRect(ck.RRectXY(ck.LTRBRect(this.x(view, g.s) + 0.5, r.y + 3.5, this.x(view, g.e) - 0.5, r.y + r.h - 3.5), 2, 2), p);
      p.setPathEffect(null);
      dash.delete();
    }
    for (const a of scene.auto) {
      const r = scene.rows[a.row];
      if (r && r.y + r.h >= visibleTop && r.y <= visibleBottom) this.drawAuto(c, a, r, scene, view);
    }
    const tr = scene.tempo && scene.rows[scene.tempo.row];
    if (scene.tempo && tr && tr.y + tr.h >= visibleTop && tr.y <= visibleBottom) this.drawTempo(c, scene.tempo, tr, scene, view);
    const pr = scene.plan && scene.rows[scene.plan.row];
    if (scene.plan && pr && pr.y + pr.h >= visibleTop && pr.y <= visibleBottom) this.drawPlan(c, scene.plan, pr, view);
    p.setStyle(ck.PaintStyle.Fill);
    // Quantize Audio's preview, over the lit selection: a yellow line at each hit, and a dark line from it to where it goes.
    if (scene.quant) for (const i of scene.quant.rows) {
      const r = scene.rows[i];
      if (!r || r.y + r.h < visibleTop || r.y > visibleBottom) continue;
      for (const m of scene.quant.moves) {
        const xf = Math.round(this.x(view, m.from)), xt = Math.round(this.x(view, m.to));
        if (Math.max(xf, xt) < 0 || Math.min(xf, xt) > w) continue;
        p.setColor(hex(ck, C.yellow));
        c.drawRect(ck.XYWHRect(xf, r.y + 2, 1, r.h - 4), p);
        if (xt === xf) continue;
        p.setColor(hex(ck, C.ink));
        c.drawRect(ck.XYWHRect(xt, r.y + 2, 1, r.h - 4), p);
        c.drawRect(ck.LTRBRect(Math.min(xf, xt), r.y + r.h / 2, Math.max(xf, xt) + 1, r.y + r.h / 2 + 1), p);
      }
    }
    const rc = scene.recording, rcr = rc && scene.rows[rc.row];
    // Loop recording: each time the playhead goes round, the next pass draws from the loop's start.
    if (rc && this.rec.s !== rc.s) this.rec = { s: rc.s, pass: 1, last: rc.s };
    // (a jump back of half the loop or more: the playhead's own estimate can step back a little)
    if (rc?.loop && scene.playhead < this.rec.last - (rc.loop.e - rc.loop.s) / 2) this.rec.pass++;
    if (rc) this.rec.last = scene.playhead;
    const rs = rc && (rc.loop && this.rec.pass > 1 ? rc.loop.s : rc.s);
    if (rc && rcr && rs !== null && scene.playhead > rs) {
      const x0 = this.x(view, rs), x1 = this.x(view, scene.playhead);
      const rr = ck.RRectXY(ck.LTRBRect(x0, rcr.y + 3, x1, rcr.y + rcr.h - 3), 2, 2);
      p.setColor(hex(ck, C.red, 0.28));
      c.drawRRect(rr, p);
      p.setColor(hex(ck, C.red));
      c.drawRect(ck.LTRBRect(x0, rcr.y + 3, x1, rcr.y + 3 + CLIP_HEAD), p);
      p.setColor(hex(ck, C.text));
      this.text(c, rc.loop ? `Recording · Pass ${this.rec.pass}` : "Recording", Math.max(x0, 0) + 6, rcr.y + 14, x1 - Math.max(x0, 0) - 12, this.smallFont);
    }
    // Drop marks are the app's blue, 1 px, as in the panels (Leo 2026-10-28).
    if (scene.trackDrop != null) {
      p.setStyle(ck.PaintStyle.Fill);
      p.setColor(hex(ck, C.accent));
      c.drawRect(ck.XYWHRect(0, scene.trackDrop - 1, w, 1), p);
    }
    const g = scene.guide, gr = g && scene.rows[g.row];
    if (!g && scene.snapLine != null) {
      const x = Math.round(this.x(view, scene.snapLine));
      if (x >= 0 && x <= w) { p.setColor(hex(ck, C.text, 0.28)); c.drawRect(ck.XYWHRect(x, visibleTop, 1, visibleBottom - visibleTop), p); }
    }
    if (g && gr) {
      const x = Math.round(this.x(view, g.tick)) + 0.5;
      p.setColor(hex(ck, C.accent));
      c.drawRect(ck.XYWHRect(x - 0.5, visibleTop, 1, visibleBottom - visibleTop), p);
      const tw = this.width(g.text, this.smallFont) + 12;
      const tx = Math.max(2, Math.min(w - tw - 2, x + 4)), ty = Math.max(visibleTop + 2, gr.y - 16);
      p.setColor(hex(ck, C.ink, 0.92));
      c.drawRRect(ck.RRectXY(ck.XYWHRect(tx, ty, tw, 15), 2, 2), p);
      p.setColor(hex(ck, C.text));
      this.text(c, g.text, tx + 6, ty + 11, Infinity, this.smallFont);
    }
    c.restore();
  }

  /** The file's levels: from its samples once they are read (a redraw follows), else from its overview. */
  private levelsOf(peaks: Float32Array, perPeak: number, pcm: Float32Array[] | null, read?: NonNullable<DrawClip["wave"]>["read"]): Levels {
    if (pcm || read) {
      const l = pcmLevels.get(peaks);
      if (l) return l;
      if (l === undefined) {
        pcmLevels.set(peaks, null);
        void (pcm ? fromPcm(pcm) : fromReads(read!.frames, read!.channels, read!.at)).then((r) => { if (r) pcmLevels.set(peaks, r); this.onSettled(); });
      }
    }
    let l = peakLevels.get(peaks);
    if (!l) peakLevels.set(peaks, (l = fromPeaks(peaks, perPeak)));
    return l;
  }

  /** This clip draws `e` now: it holds it, and lets go of the shape it drew before. */
  private use(clipKey: string, e: WaveEntry) {
    const prev = this.lastOf.get(clipKey);
    if (prev?.key === e.key) { prev.seen = this.frameNo; return; }
    e.refs++;
    this.lastOf.set(clipKey, { key: e.key, seen: this.frameNo });
    if (prev) this.release(prev.key);
  }
  private release(key: string) {
    const e = this.waves.get(key);
    if (!e || --e.refs > 0) return;
    deleteWave(e);
    this.waves.delete(key);
  }

  /**
   * Builds the waveforms of the clips in view that need it, nearest the
   * pointer first, until this frame's build time is spent; the others keep
   * their last shape, stretched, and catch up over the next frames (Leo
   * 2026-10-29: every clip rebuilt in one frame made zooming stutter).
   */
  private planWaves(scene: Scene, view: View) {
    this.budget = BUILD_MS;
    const fx = view.focusX ?? view.width / 2;
    const todo: { clip: DrawClip; x0: number; w: number; h: number; d: number }[] = [];
    const t0 = view.scrollTick - 1, t1 = view.scrollTick + view.width / view.pxPerTick + 1;
    for (const i of this.clipsIn(scene, t0, t1, (r) => { const ty = rowTop(view, r); return !(ty + r.h < RULER_H || ty > view.height); })) {
      const clip = scene.clips[i], r = scene.rows[clip.row];
      if (!clip.wave || !r) continue;
      const ty = rowTop(view, r);
      if (ty + r.h < RULER_H || ty > view.height) continue;
      const x0 = this.x(view, clip.s), x1 = this.x(view, clip.e);
      if (x1 < 0 || x0 > view.width) continue;
      todo.push({ clip, x0, w: x1 - x0, h: r.h - 6 - (r.kind === "lane" ? 0 : CLIP_HEAD), d: Math.max(0, x0 - fx, fx - x1) });
    }
    todo.sort((a, b) => a.d - b.d);
    for (const t of todo) this.wavePath(t.clip, t.x0, t.w, t.h, view, true);
  }

  // The waveform as Leo picked (design B, 2026-10-27): zoomed out, a light
  // peak shape with the loudness (RMS) solid inside it; zoomed in past the
  // overview, a strip per channel with the samples as a line filled to the
  // centre. `outer` is filled light, `inner` solid (or stroked for samples).
  // `plan`: the build-ahead pass (planWaves), which builds only while this
  // frame has build time left; drawing builds only when no earlier shape can
  // stand in (a new clip, an edit, or a stretch that no longer covers it).
  private wavePath(clip: DrawClip, x0: number, width: number, height: number, view: View, plan = false): { e: WaveEntry; sx: number } | null {
    const wv = clip.wave;
    if (!wv || width < 2 || height < 4) return null;
    const framesPerPx = wv.framesPerTick / view.pxPerTick;
    // Source frame at x px from the clip's start (warp markers bend it).
    const at = wv.warped?.at;
    const fr = at ? (x: number) => at(x / view.pxPerTick) : (x: number) => wv.frameAtS + x * framesPerPx;
    const pcm = wv.pcm?.length ? wv.pcm : null;
    const line = !!pcm && framesPerPx < wv.perPeak / 2;
    const whole = wv.pcmFrom === undefined ? pcm : null; // a disk file's pcm is only the part on screen
    // A clip much wider than the screen: build only the visible part and a
    // screen either side (room for the stretched shape while zooming out), in
    // 1024 px steps so scrolling rebuilds it now and then. Building all of a
    // long clip zoomed in read every sample under it and sent a mesh of tens
    // of thousands of columns to the GPU on each zoom step (Leo's zoom lag,
    // 2026-10-28); it also stopped drawing past 20000 px.
    // The sample line takes half a screen either side, in 512 px steps: its
    // antialiased line costs the GPU by its points on every frame.
    const windowed = line || width > 3 * view.width;
    const side = line ? view.width / 2 : view.width, step = line ? 512 : 1024;
    const a0 = windowed ? Math.max(0, Math.floor((-x0 - side) / step) * step) : 0;
    const a1 = windowed ? Math.min(Math.ceil(width), Math.ceil((view.width + side - x0) / step) * step) : Math.ceil(width);
    const levels = line ? null : this.levelsOf(wv.peaks, wv.perPeak, whole, wv.read);
    // What the shape shows: the same for every copy of the file placed the same way.
    const hard = `${this.dpr}|${srcId(wv.peaks)}|${wv.frameAtS}|${wv.framesPerTick}|${height}|${wv.gain}|${wv.warped?.sig ?? ""}|${wv.line?.sig ?? ""}`;
    const key = `${hard}|${line}|${!!pcm}|${wv.pcmFrom ?? ""}|${!!levels?.sq}|${view.pxPerTick}|${a0}|${a1}`;
    const fresh = this.waves.get(key);
    if (fresh) { this.use(clip.key, fresh); return { e: fresh, sx: 1 }; }
    // The shape this clip drew last stands in, stretched, while its new one
    // waits. While zooming, the last shape is stretched (its width and visible
    // part change with every step) and rebuilt once the zoom rests, sooner
    // when stretched past half or double (it goes coarse), and always when it
    // no longer covers the screen: a long zoom-out shrank the built part and
    // left the rest of the clip empty (Leo, 2026-10-28 15:37).
    const last = this.lastOf.get(clip.key), old = last && this.waves.get(last.key);
    if (old && old.hard === hard) {
      const sx = view.pxPerTick / old.px;
      const v0 = Math.max(0, -x0), v1 = Math.min(width, view.width - x0);
      if (old.a0 * sx <= v0 + 1 && old.a1 * sx >= v1 - 1) {
        if (old.px !== view.pxPerTick && sx > 0.5 && sx < 2 && performance.now() - this.zoomAt < 200) {
          this.settle ??= window.setTimeout(() => { this.settle = null; this.onSettled(); }, 220);
          last.seen = this.frameNo;
          return { e: old, sx };
        }
        if (!plan || this.budget <= 0) { this.deferred = true; last.seen = this.frameNo; return { e: old, sx }; }
      }
    }
    if (plan && this.budget <= 0) return null; // drawing builds it: nothing can stand in
    const t0 = performance.now();
    const e = this.buildWave(clip, fr, framesPerPx, line, line ? pcm : whole, levels, a0, a1, height, key, hard, view);
    this.budget -= performance.now() - t0 + (line ? e.pts * this.lineMsPerPt : 0);
    this.waves.set(key, e);
    this.use(clip.key, e);
    return { e, sx: 1 };
  }

  private buildWave(clip: DrawClip, fr: (x: number) => number, framesPerPx: number, line: boolean, pcm: Float32Array[] | null, levels: Levels | null,
    a0: number, a1: number, height: number, key: string, hard: string, view: View): WaveEntry {
    const wv = clip.wave!;
    // The clip's gain at a source frame, with its gain line.
    const lineAt = wv.line?.at;
    const gainAt = lineAt ? (f: number) => wv.gain * lineAt(f) : () => wv.gain;
    const ck = this.ck;
    let outerShape: Shape = null, innerShape: Shape = null, count = 0;
    const parts: LinePart[] = [];
    // Clipped peaks (Ardour): 2 px red marks at the tips, judged on the file's samples before clip gain or waveform zoom.
    const hot: number[] = [], mids: number[] = [];
    const hotRect = (xa: number, xb: number, ya: number, yb: number) => hot.push(xa, ya, xb, ya, xb, yb, xa, ya, xb, yb, xa, yb);
    if (line) {
      const n = pcm!.length >= 2 && height >= 40 ? 2 : 1, strip = height / n;
      for (let ch = 0; ch < n; ch++) {
        // `data` starts at source frame `off` (the part on screen of a file on disk), else at 0.
        const data = pcm![ch], off = wv.pcmFrom ?? 0, len = off + data.length, mid = strip * ch + strip / 2, amp = (strip / 2) * 0.9;
        mids.push(mid);
        const y = (v: number, f: number) => mid - Math.max(-1, Math.min(1, v * gainAt(f))) * amp;
        const mark = (px: number, v: number, f: number) => { if (Math.abs(v) >= CLIP_LEVEL) { const py = y(v, f); hotRect(px - 1 - a0, px + 1 - a0, py - 1, py + 1); } };
        const pts: [number, number][] = [];
        if (framesPerPx < 1) {
          // Fewer samples than pixels: join the samples themselves.
          const f0 = Math.max(off, Math.floor(fr(a0))), f1 = Math.min(len - 1, Math.ceil(fr(a1)));
          // Warped: each sample at its own place (frame → px by stepping, the map being monotonic).
          let x = a0;
          for (let f = f0; f <= f1; f++) {
            const v = data[f - off];
            if (wv.warped) { while (x < a1 && fr(x + 1) <= f) x++; const a = fr(x), b = fr(x + 1); pts.push([x + (b > a ? (f - a) / (b - a) : 0), y(v, f)]); }
            else pts.push([(f - wv.frameAtS) / framesPerPx, y(v, f)]);
            mark(pts[pts.length - 1][0], v, f);
          }
          // Two pixels or more a sample (the super zoom, as Ableton): the
          // curve the samples make, a point per pixel (Leo picked it without
          // sample dots, 2026-10-27).
          if (framesPerPx <= 0.5) {
            pts.length = 0;
            for (let x = a0; x <= a1; x++) {
              const t = fr(x);
              if (t < off - TAPS || t > len + TAPS) continue;
              pts.push([x, y(sampleAt(data, t - off), t)]);
            }
          }
        } else {
          // A few samples per pixel: each device pixel's column spans its lowest to highest sample.
          const dpr = this.dpr;
          for (let d = Math.floor(a0 * dpr); d <= a1 * dpr; d++) {
            const x = d / dpr, f0 = Math.floor(fr(x)), f1 = Math.floor(fr((d + 1) / dpr));
            if (f1 <= off || f0 >= len) continue;
            let lo = Infinity, hi = -Infinity;
            for (let f = Math.max(off, f0); f < Math.min(len, Math.max(f1, f0 + 1)); f++) { const v = data[f - off]; if (v < lo) lo = v; if (v > hi) hi = v; }
            pts.push([x, y(lo, f0)]);
            if (hi !== lo) pts.push([x, y(hi, f0)]);
            mark(x, lo, f0); mark(x, hi, f0);
          }
        }
        if (!pts.length) continue;
        count += pts.length;
        for (const pt of pts) pt[0] -= a0;
        // A piece ends on the next one's first point, so the line runs on and the fills meet without overlapping.
        for (let i = 0; i < pts.length;) {
          const k = Math.floor(pts[i][0] / PART_PX);
          let j = i + 1;
          while (j < pts.length && Math.floor(pts[j][0] / PART_PX) === k) j++;
          const seg = pts.slice(i, Math.min(pts.length, j + 1));
          // Triangles, not paths: a filled or unantialiased path of a
          // zigzag goes to the GPU as a stencil of overlapping fans, every
          // pixel of the clip drawn hundreds of times a frame (2026-10-29).
          // The fill to the centre: a quad a segment, split where it crosses.
          const fillTri: number[] = [];
          for (let n = 0; n + 1 < seg.length; n++) {
            const [xa, ya] = seg[n], [xb, yb] = seg[n + 1];
            if (xb <= xa) continue;
            if ((ya - mid) * (yb - mid) < 0) {
              const xc = xa + ((xb - xa) * (mid - ya)) / (yb - ya);
              fillTri.push(xa, mid, xa, ya, xc, mid, xc, mid, xb, yb, xb, mid);
            } else fillTri.push(xa, mid, xa, ya, xb, yb, xa, mid, xb, yb, xb, mid);
          }
          let inner: Path | Vertices | null;
          if (framesPerPx >= 1) {
            // A column per device pixel: the line as a 1.5 px quad a segment, a little longer so the joins close,
            // with a rim a device pixel wide fading out along each side (antialiased, still triangles).
            const w = 0.75, e = 0.5 / this.dpr, tri: number[] = [], col: number[] = [], idx: number[] = [];
            for (let n = 0; n + 1 < seg.length; n++) {
              const [xa, ya] = seg[n], [xb, yb] = seg[n + 1], dx = xb - xa, dy = yb - ya, len = Math.hypot(dx, dy);
              if (!len) continue;
              const ux = (dx / len) * w, uy = (dy / len) * w, px = -dy / len, py = dx / len;
              const ax = xa - ux, ay = ya - uy, bx = xb + ux, by = yb + uy, o = tri.length / 2;
              for (const d of [-(w + e), -(w - e), w - e, w + e]) tri.push(ax + px * d, ay + py * d, bx + px * d, by + py * d);
              col.push(0x00ffffff, 0x00ffffff, 0xffffffff, 0xffffffff, 0xffffffff, 0xffffffff, 0x00ffffff, 0x00ffffff);
              for (let r = 0; r < 3; r++) { const q = o + r * 2; idx.push(q, q + 1, q + 3, q, q + 3, q + 2); }
            }
            inner = tri.length ? ck.MakeVertices(ck.VertexMode.Triangles, tri, null, new Uint32Array(col), idx, false) : null;
          } else {
            const b = new ck.PathBuilder();
            seg.forEach(([px, py], n) => { if (n) b.lineTo(px, py); else b.moveTo(px, py); });
            inner = b.detachAndDelete();
          }
          const outer = fillTri.length ? ck.MakeVertices(ck.VertexMode.Triangles, fillTri, null, null, null, false) : null;
          parts.push({ x0: seg[0][0], x1: seg[seg.length - 1][0], outer, inner });
          i = j;
        }
      }
    } else {
      // A column per device pixel (two per point on Retina), flat-topped and
      // on whole pixels so the edges stay sharp (Leo's crisper waveforms,
      // 2026-10-27). Each column reads only its own frames, from the levels
      // and (with the samples) the samples at its ends, so it never borrows
      // its neighbour's peak when zoomed in.
      const dpr = this.dpr, snap = (v: number) => Math.round(v * dpr) / dpr;
      const mid = snap(height / 2), amp = mid * 0.95;
      const l = levels!;
      mids.push(mid);
      const clipped: boolean[] = [];
      const d0 = Math.floor(a0 * dpr), d1 = Math.ceil(a1 * dpr);
      const top: number[] = [], loud: number[] = [];
      for (let d = d0; d < d1; d++) {
        const f0 = fr(d / dpr), f1 = fr((d + 1) / dpr);
        const m = f1 <= 0 ? 0 : peakIn(l, pcm, f0, f1);
        // The loudness never over less than an overview bin: over a few samples it would be the peak.
        const rms = rmsIn(l, f0, f1, wv.perPeak);
        const g = gainAt(f0);
        clipped.push(m >= CLIP_LEVEL);
        // Under half a device pixel is nothing, as the whole-pixel columns had it (a decay's tail ends rather than thins out).
        const cut = (v: number) => (v * dpr < 0.5 ? 0 : v);
        top.push(cut(Math.min(1, m * g) * amp));
        // Without the samples yet, a third of the peak stands in for the loudness.
        loud.push(cut(Math.min(1, (rms !== null ? rms * 1.4 : m / 3) * g, m * g) * amp));
      }
      // A peak rim of a few pixels round the loudness reads as a grey outline
      // (Leo, 2026-10-29: "drop"): where it is under RIM_PX on average over
      // the nearby columns, the loudness fills to the peak. Averaged, so a
      // rim near the limit doesn't speckle column by column.
      const sum = [0];
      for (let i = 0; i < top.length; i++) sum.push(sum[i] + top[i] - loud[i]);
      const half = Math.round(4 * dpr);
      for (let i = 0; i < top.length; i++) {
        const a = Math.max(0, i - half), b = Math.min(top.length, i + half + 1);
        if ((sum[b] - sum[a]) / (b - a) < RIM_PX) loud[i] = top[i];
      }
      const x = (i: number) => (d0 + i) / dpr - a0;
      // The outline through the columns' middles, filled, with a faded rim
      // one device pixel wide along it (alpha 1 inside to 0 outside): the
      // edges are antialiased as a path's would be, but stay triangles
      // (Leo, 2026-10-29: smoother edges at the same speed). Points closer
      // than a quarter pixel to the line through their neighbours go.
      const h = 0.5 / dpr, tol = 0.25 / dpr;
      const X = new Float64Array(top.length + 2), V = new Float64Array(top.length + 2);
      const mesh = (v: number[]) => {
        const n = v.length;
        if (!n) return null;
        let m = 0;
        X[m] = x(0); V[m++] = v[0];
        for (let i = 0; i < n; i++) {
          const xc = x(i) + h, vi = v[i];
          // Drop the last point when it sits on the line from the one before it to this one.
          if (m >= 2) {
            const xa = X[m - 2], va = V[m - 2];
            if (Math.abs(va + ((vi - va) * (X[m - 1] - xa)) / (xc - xa) - V[m - 1]) < tol) m--;
          }
          X[m] = xc; V[m++] = vi;
        }
        X[m] = x(n); V[m++] = v[n - 1];
        // Four points each (inner and outer, top and bottom; 16-bit indices, so at most 16383 of them).
        const step = Math.ceil(m / 16383);
        const pts = new Float32Array(Math.ceil(m / step) * 8), col = new Uint32Array(Math.ceil(m / step) * 4), idx: number[] = [];
        let q = 0, prevZero = true;
        for (let k = 0; k < m; k += step) {
          // The outward normal of the top edge (y = mid - v), averaged over the two segments and stretched at corners (at most 2x).
          const kp = Math.max(0, k - step), kn = Math.min(m - 1, k + step);
          let ax = 0, ay = 0, bx = 0, by = 0;
          if (kp < k) { const ex = X[k] - X[kp], ey = V[kp] - V[k], l = Math.hypot(ex, ey) || 1; ax = ey / l; ay = -ex / l; }
          if (kn > k) { const ex = X[kn] - X[k], ey = V[k] - V[kn], l = Math.hypot(ex, ey) || 1; bx = ey / l; by = -ex / l; }
          let ux = ax + bx, uy = ay + by;
          const ul = Math.hypot(ux, uy) || 1; ux /= ul; uy /= ul;
          const c = Math.max(0.5, kn > k ? ux * bx + uy * by : ux * ax + uy * ay);
          const nx = (ux / c) * h, ny = (uy / c) * h, yv = mid - V[k];
          const iy = Math.min(mid, yv - ny), oy = yv + ny, o = q * 8;
          pts[o] = X[k] - nx; pts[o + 1] = iy; pts[o + 2] = X[k] + nx; pts[o + 3] = oy;
          pts[o + 4] = X[k] - nx; pts[o + 5] = 2 * mid - iy; pts[o + 6] = X[k] + nx; pts[o + 7] = 2 * mid - oy;
          col[q * 4] = 0xffffffff; col[q * 4 + 1] = 0x00ffffff; col[q * 4 + 2] = 0xffffffff; col[q * 4 + 3] = 0x00ffffff;
          const zero = V[k] <= 0;
          if (q > 0 && !(zero && prevZero)) {
            const a0 = (q - 1) * 4, b0 = q * 4;
            // Body between the inner edges, then the fading rims, top and bottom.
            idx.push(a0, b0, b0 + 2, a0, b0 + 2, a0 + 2,
              a0, b0, b0 + 1, a0, b0 + 1, a0 + 1,
              a0 + 2, b0 + 2, b0 + 3, a0 + 2, b0 + 3, a0 + 3);
          }
          prevZero = zero;
          q++;
        }
        count += idx.length;
        return idx.length ? ck.MakeVertices(ck.VertexMode.Triangles, pts.subarray(0, q * 8), null, col.subarray(0, q * 4), idx, false) : null;
      };
      outerShape = mesh(top);
      innerShape = mesh(loud);
      const tip = Math.min(2, mid);
      for (let i = 0; i < top.length;) {
        let j = i + 1;
        while (j < top.length && clipped[j] === clipped[i] && top[j] === top[i]) j++;
        if (clipped[i] && top[i] > 0) { hotRect(x(i), x(j), mid - top[i], mid - top[i] + tip); hotRect(x(i), x(j), mid + top[i] - tip, mid + top[i]); }
        i = j;
      }
    }
    const hotShape = hot.length ? ck.MakeVertices(ck.VertexMode.Triangles, hot, null, null, null, false) : null;
    return { key, hard, a0, a1, px: view.pxPerTick, outer: outerShape, inner: innerShape, line, o: a0, refs: 0, pts: count, drawn: false,
      dense: line && framesPerPx >= 1, parts, hot: hotShape, mids };
  }

  /** Another project opens in this page: its clips' shapes go. */
  forget() {
    for (const w of this.waves.values()) deleteWave(w);
    this.waves.clear();
    this.lastOf.clear();
  }

  /** Fades as Live draws them: the part above each curve darkened, the curve, and (handles) the squares and diamonds on hover. */
  private drawFades(c: Canvas, f: NonNullable<DrawClip["fade"]>, x0: number, x1: number, top: number, bottom: number, px: number, handles = false, color = C.white) {
    const ck = this.ck, p = this.paint;
    const len = x1 - x0;
    const fin = Math.min(f.fin * px, len), fout = Math.min(f.fout * px, len - fin);
    const curve = (a: number, b: number, rising: boolean, shape: FadeShape) => {
      const pts: number[] = [];
      for (let i = 0; i <= 24; i++) {
        const u = i / 24;
        pts.push(a + (b - a) * u, bottom - fadeAt(u, rising, shape) * (bottom - top));
      }
      return pts;
    };
    if (handles) return this.drawFadeHandles(c, f, x0, x1, fin, fout, top, bottom, color);
    for (const [a, b, rising, shape] of [[x0, x0 + fin, true, f.inShape], [x1 - fout, x1, false, f.outShape]] as const) {
      if (b - a < 1 || (rising ? f.xin : f.xout)) continue;
      const pts = curve(a, b, rising, shape);
      const shade = this.poly([...pts, ...(rising ? [a, top] : [b, top])]);
      p.setColor(ck.Color4f(0, 0, 0, 0.45));
      c.drawPath(shade, p);
      shade.delete();
      const line = new ck.PathBuilder();
      line.moveTo(pts[0], pts[1]);
      for (let i = 2; i < pts.length; i += 2) line.lineTo(pts[i], pts[i + 1]);
      const path = line.detachAndDelete();
      p.setStyle(ck.PaintStyle.Stroke); p.setStrokeWidth(1.25); p.setColor(ck.Color4f(1, 1, 1, 0.85));
      c.drawPath(path, p);
      p.setStyle(ck.PaintStyle.Fill);
      path.delete();
    }
  }

  /** The squares and diamonds, drawn after the clip's title so it never covers them. */
  private drawFadeHandles(c: Canvas, f: NonNullable<DrawClip["fade"]>, x0: number, x1: number, fin: number, fout: number, top: number, bottom: number, color: string) {
    const ck = this.ck, p = this.paint;
    if (!f.handles) return;
    const hy = handleY(top);
    // As Live's (Leo 2026-10-28, "similar to live, also colored in track color", then "smaller, without
    // white borders"): small, solid in the track's color inside a 1 px dark edge.
    const fill = hex(ck, color), edge = hex(ck, C.ink);
    const square = (hx: number, r: number, col: Float32Array) => { p.setColor(col); c.drawRect(ck.LTRBRect(hx - r, hy - r, hx + r, hy + r), p); };
    for (const hx of f.xout ? [x0 + fin] : [x0 + fin, x1 - fout]) {
      square(hx, 3, edge);
      square(hx, 2, fill);
    }
    // Diamonds: drag up or down to bend the curve; a double-click straightens it.
    for (const [a, b, rising, shape] of [[x0, x0 + fin, true, f.inShape], [x1 - fout, x1, false, f.outShape]] as const) {
      if (b - a < 16 || (rising ? f.xin : f.xout)) continue;
      const [dx, dy] = curveMid(a, b, top, bottom, rising, shape);
      for (const [r, col] of [[4, edge], [3, fill]] as const) {
        p.setColor(col);
        const dia = this.poly([dx, dy - r, dx + r, dy, dx, dy + r, dx - r, dy]);
        c.drawPath(dia, p); dia.delete();
      }
    }
  }

  /**
   * The tempo track: the signatures as small tags along the top, then the
   * tempo as a line (flat, a jump at a step, straight along a ramp) with
   * its points as squares and their BPM beside them, as Pro Tools draws it.
   */
  private drawTempo(c: Canvas, t: TempoDraw, r: Row, scene: Scene, view: View) {
    const ck = this.ck, p = this.paint, w = view.width;
    const { top, bottom } = tempoBox(r);
    const y = (b: number) => bottom - ((b - t.lo) / Math.max(1e-9, t.hi - t.lo)) * (bottom - top);
    p.setStyle(ck.PaintStyle.Fill);
    // Signatures: a tag at each start, a 1 px line down to the tempo area.
    t.sigs.forEach((s, i) => {
      const x = this.x(view, s.tick), next = t.sigs[i + 1] ? this.x(view, t.sigs[i + 1].tick) : Infinity;
      if (next < 0 || x > w) return;
      const lw = this.width(s.label, this.smallFont) + 8, at = Math.max(x, Math.min(0, next - lw - 2));
      p.setColor(hex(ck, C.marker));
      c.drawRRect(ck.RRectXY(ck.XYWHRect(at + 1, r.y + 3, lw, 13), 1, 1), p);
      p.setColor(hex(ck, C.text));
      this.text(c, s.label, at + 5, r.y + 13, Infinity, this.smallFont);
      if (i) { p.setColor(hex(ck, C.text2, 0.5)); c.drawRect(ck.XYWHRect(Math.round(x), r.y + 3, 1, r.h - 6), p); }
    });
    // The line: from the song's tempo, through each change.
    const color = scene.accent;
    const line = new ck.PathBuilder(), fill = new ck.PathBuilder();
    let prev = t.bpm0;
    line.moveTo(Math.min(0, this.x(view, 0)), y(prev));
    fill.moveTo(Math.min(0, this.x(view, 0)), bottom);
    fill.lineTo(Math.min(0, this.x(view, 0)), y(prev));
    for (const q of t.pts) {
      const x = this.x(view, q.tick);
      if (!q.ramp) { line.lineTo(x, y(prev)); fill.lineTo(x, y(prev)); }
      line.lineTo(x, y(q.bpm)); fill.lineTo(x, y(q.bpm));
      prev = q.bpm;
    }
    line.lineTo(Math.max(w, this.x(view, t.pts.at(-1)?.tick ?? 0)), y(prev));
    fill.lineTo(Math.max(w, this.x(view, t.pts.at(-1)?.tick ?? 0)), y(prev));
    fill.lineTo(Math.max(w, this.x(view, t.pts.at(-1)?.tick ?? 0)), bottom);
    fill.close();
    const fp = fill.detachAndDelete(), lp = line.detachAndDelete();
    p.setColor(hex(ck, color, 0.12));
    c.drawPath(fp, p);
    p.setStyle(ck.PaintStyle.Stroke);
    p.setStrokeWidth(1.5);
    p.setColor(hex(ck, color));
    c.drawPath(lp, p);
    fp.delete(); lp.delete();
    p.setStyle(ck.PaintStyle.Fill);
    // The song's tempo at the left edge, then each change's: a square and its BPM, unless they would crowd.
    const label = (text: string, x: number, yy: number) => {
      p.setColor(hex(ck, C.text));
      this.text(c, text, x, Math.max(top + 9, Math.min(bottom - 2, yy - 4)), Infinity, this.smallFont);
    };
    const first = t.pts.find((q) => this.x(view, q.tick) > 0);
    if (!first || this.x(view, first.tick) > 40) label(t.label(t.pts.filter((q) => this.x(view, q.tick) <= 0).at(-1)?.bpm ?? t.bpm0), 4, y(t.pts.filter((q) => this.x(view, q.tick) <= 0).at(-1)?.bpm ?? t.bpm0));
    let lastX = -Infinity;
    for (const q of t.pts) {
      const x = this.x(view, q.tick);
      if (x < -40 || x > w + 4) continue;
      const sel = t.sel === q.id, hov = t.hover === q.id, s = sel || hov ? 7 : 5;
      p.setColor(hex(ck, sel ? C.text : color));
      c.drawRect(ck.XYWHRect(Math.round(x - s / 2), Math.round(y(q.bpm) - s / 2), s, s), p);
      if (sel) {
        p.setStyle(ck.PaintStyle.Stroke); p.setStrokeWidth(1); p.setColor(hex(ck, color));
        c.drawRect(ck.XYWHRect(Math.round(x - s / 2) - 0.5, Math.round(y(q.bpm) - s / 2) - 0.5, s + 1, s + 1), p);
        p.setStyle(ck.PaintStyle.Fill);
      }
      if (x - lastX > 36) { label(t.label(q.bpm), x + 5, y(q.bpm)); lastX = x; }
    }
  }

  /**
   * The Plan row: phrase lines a step brighter than bars, locked bars as a grey band with a padlock line, the
   * sections' names and vibe words, the marks, the tension line with its points (orange under it where the mix
   * missed it, the heard line dashed and faint), my selection, and an agent's work glowing in its color with where
   * it lands.
   */
  private drawPlan(c: Canvas, t: PlanDraw, r: Row, view: View) {
    const ck = this.ck, p = this.paint, w = view.width, b = planBox(r);
    const X = (tick: number) => this.x(view, tick);
    const y = (lv: number) => b.bottom - (Math.max(0, Math.min(10, lv)) / 10) * (b.bottom - b.top);
    p.setStyle(ck.PaintStyle.Fill);
    for (const tk of t.phraseTicks) { const x = Math.round(X(tk)); if (x < -1 || x > w) continue; p.setColor(hex(ck, C.ctl)); c.drawRect(ck.XYWHRect(x, r.y, 1, r.h - 1), p); }
    for (const l of t.locks) {
      const x0 = X(l.s), x1 = X(l.e);
      if (x1 < 0 || x0 > w) continue;
      p.setColor(hex(ck, C.white, 0.04)); c.drawRect(ck.LTRBRect(x0, r.y, x1, r.y + r.h - 1), p);
      p.setColor(hex(ck, C.text3)); c.drawRect(ck.LTRBRect(x0, r.y, x1, r.y + 2), p);
      p.setColor(hex(ck, C.text2)); this.text(c, "Locked from Claude", Math.max(x0, 0) + 5, r.y + r.h - 8, x1 - Math.max(x0, 0) - 10, this.smallFont);
    }
    // Selected bars: light blue thin enough that the phrase lines, words and line stay readable through it.
    if (t.sel) { p.setColor(hex(ck, C.selTime, 0.3)); c.drawRect(ck.LTRBRect(X(t.sel.s), r.y, X(t.sel.e), r.y + r.h - 1), p); }
    // The tension line: filled under, points as squares.
    if (t.line.length) {
      // What the mix did first (dashed, grey), so the planned line stays on top where they agree.
      p.setStyle(ck.PaintStyle.Stroke);
      // What the mix did, only until the next edit (Leo 2026-11-30, "go b").
      if (t.heard && t.heard.length > 1 && !t.stale) {
        const hl = new ck.PathBuilder();
        t.heard.forEach(([tk, lv], i) => (i ? hl.lineTo(X(tk), y(lv)) : hl.moveTo(X(tk), y(lv))));
        const hp = hl.detachAndDelete(), dash = ck.PathEffect.MakeDash([3, 2]);
        p.setPathEffect(dash); p.setStrokeWidth(1); p.setColor(hex(ck, C.text, 0.55)); c.drawPath(hp, p); p.setPathEffect(null);
        dash.delete(); hp.delete();
      }
      p.setStyle(ck.PaintStyle.Fill);
      const line = new ck.PathBuilder(), fill = new ck.PathBuilder();
      t.line.forEach(([tk, lv], i) => { const x = X(tk), yy = y(lv); if (i) { line.lineTo(x, yy); fill.lineTo(x, yy); } else { line.moveTo(x, yy); fill.moveTo(x, b.bottom + 4); fill.lineTo(x, yy); } });
      fill.lineTo(X(t.line[t.line.length - 1][0]), b.bottom + 4); fill.close();
      const fp = fill.detachAndDelete(), lp = line.detachAndDelete();
      p.setColor(hex(ck, t.look.color, 0.12)); c.drawPath(fp, p);
      p.setStyle(ck.PaintStyle.Stroke); p.setStrokeWidth(2); p.setColor(hex(ck, t.look.color)); c.drawPath(lp, p);
      fp.delete(); lp.delete();
      p.setStyle(ck.PaintStyle.Fill);
      for (const q of t.pts) {
        const x = X(q.tick);
        if (x < -6 || x > w + 6) continue;
        const big = q.i === t.hover || q.i === t.drag, s = big ? 7 : 5;
        p.setColor(hex(ck, q.i === t.drag ? C.text : t.look.color));
        c.drawRect(ck.XYWHRect(Math.round(x - s / 2), Math.round(y(q.level) - s / 2), s, s), p);
        // While dragging, its value beside it (critics' rec 1): "7 / 10".
        if (q.i === t.drag) { p.setColor(hex(ck, C.text)); this.text(c, `${Math.round(q.level * 10) / 10} / 10`, x + 8, y(q.level) - 6, 60, this.smallFont); }
      }
    }
    // Sections and vibe words, then the marks.
    for (const s of t.sections) {
      const x0 = X(s.s), x1 = Math.min(X(s.e), w);
      if (x1 < 0 || x0 > w) continue;
      p.setColor(hex(ck, C.text2)); c.drawRect(ck.XYWHRect(Math.round(x0), r.y + 2, 1, 24), p);
      const at = Math.max(x0, 0) + 5, room = x1 - at - 6, l1 = r.y + 12, l2 = b.secs - 1;
      p.setColor(hex(ck, C.text)); this.text(c, s.name, at, l1, room, this.smallFont);
      const nw = this.width(s.name, this.smallFont);
      // Vibe words beside the name when they fit whole, else wrapped onto the second line between words (rec 4).
      if (s.vibe) {
        p.setColor(hex(ck, C.vibe));
        if (this.width(`· ${s.vibe}`, this.smallFont) <= room - nw - 4) this.text(c, `· ${s.vibe}`, at + nw + 4, l1, room - nw - 4, this.smallFont);
        else {
          const ws = s.vibe.split(" "), one: string[] = [];
          while (ws.length && this.width(`· ${[...one, ws[0]].join(" ")}`, this.smallFont) <= room - nw - 4) one.push(ws.shift()!);
          if (one.length) this.text(c, `· ${one.join(" ")}`, at + nw + 4, l1, room - nw - 4, this.smallFont);
          if (ws.length) this.text(c, ws.join(" "), at, l2, room, this.smallFont);
        }
      }
    }
    // Marks are pins (Leo 2026-11-30, pick A on "should this be pins? could be cluttered easily"): a 7 px square on
    // its bar line, its words beside it only when they fit whole before the next pin; a click opens it.
    t.marks.forEach((m, i) => {
      const x = Math.round(X(m.tick)), next = t.marks[i + 1] ? X(t.marks[i + 1].tick) : w;
      if (next < 0 || x > w) return;
      const col = hex(ck, m.miss ? C.orange : C.text2);
      p.setColor(col); c.drawRect(ck.XYWHRect(x, b.secs + 2, 1, 12), p);
      c.drawRRect(ck.RRectXY(ck.XYWHRect(x, b.marks - PIN, PIN, PIN), 1, 1), p);
      const words = m.miss ? `${m.text} · not heard` : m.text;
      if (this.width(words, this.smallFont) <= next - x - PIN - 10) this.text(c, words, x + PIN + 4, b.marks - 1, next - x - PIN - 8, this.smallFont);
    });
    // An agent at work: its color glowing over the asked bars, a dashed line where its edit lands.
    for (const k of t.work) {
      const x0 = X(k.s), x1 = X(k.e);
      if (x1 < 0 || x0 > w) continue;
      p.setColor(hex(ck, k.color, 0.16)); c.drawRect(ck.LTRBRect(x0, r.y, x1, r.y + r.h - 1), p);
      p.setColor(hex(ck, k.color)); c.drawRect(ck.LTRBRect(x0, r.y, x0 + 1, r.y + r.h - 1), p); c.drawRect(ck.LTRBRect(x1 - 1, r.y, x1, r.y + r.h - 1), p);
      const lx = k.land !== null ? X(k.land) : x1;
      if (k.land !== null) for (let yy = r.y; yy < r.y + r.h - 1; yy += 5) c.drawRect(ck.XYWHRect(Math.round(lx), yy, 1, 3), p);
      const tw = this.width(k.label, this.smallFont) + 8;
      p.setColor(hex(ck, C.lane)); c.drawRect(ck.XYWHRect(lx + 2, r.y + r.h - 17, tw, 13), p);
      p.setColor(hex(ck, k.color)); this.text(c, k.label, lx + 6, r.y + r.h - 7, Infinity, this.smallFont);
    }
  }

  /** An automation lane (AUT-52): the line in the track colour over a 12 % fill, points as dots, Off lanes grey. */
  private drawAuto(c: Canvas, a: AutoDraw, r: Row, scene: Scene, view: View) {
    const ck = this.ck, p = this.paint, w = view.width;
    const { top, bottom } = autoBox(r);
    p.setStyle(ck.PaintStyle.Fill);
    if (a.range) {
      p.setColor(hex(ck, scene.accent, 0.22));
      c.drawRect(ck.LTRBRect(this.x(view, a.range.s), r.y, this.x(view, a.range.e), r.y + r.h - 1), p);
    }
    // A lane with no points draws the control's own value, flat.
    const pts = a.pts.length ? a.pts : [{ id: "", tick: 0, f: a.base }];
    // On its track the line is white over the clips (a line in the track's color would vanish on them), with a dark rim.
    const color = a.rec ? C.red : !a.read ? C.tickBar : r.over ? C.white : a.color;
    const alpha = (a.read ? 1 : 0.6) * (a.pts.length ? 1 : 0.5);
    const y = (f: number) => bottom - f * (bottom - top);
    // Only the points in view, and one either side so the line reaches the edges.
    const t0 = view.scrollTick, t1 = view.scrollTick + w / view.pxPerTick;
    let i0 = pts.findIndex((q) => q.tick >= t0);
    if (i0 < 0) i0 = pts.length - 1; else i0 = Math.max(0, i0 - 1);
    let i1 = pts.findIndex((q) => q.tick > t1);
    i1 = i1 < 0 ? pts.length - 1 : i1;
    const xy = pts.slice(i0, i1 + 1).map((q) => ({ id: q.id, x: this.x(view, q.tick), y: y(q.f) }));
    const line = new ck.PathBuilder();
    line.moveTo(Math.min(0, xy[0].x), xy[0].y);
    for (const q of xy) line.lineTo(q.x, q.y);
    line.lineTo(Math.max(w, xy[xy.length - 1].x), xy[xy.length - 1].y);
    const stroke = line.detachAndDelete();
    const fillB = new ck.PathBuilder();
    fillB.moveTo(Math.min(0, xy[0].x), bottom);
    fillB.lineTo(Math.min(0, xy[0].x), xy[0].y);
    for (const q of xy) fillB.lineTo(q.x, q.y);
    fillB.lineTo(Math.max(w, xy[xy.length - 1].x), xy[xy.length - 1].y);
    fillB.lineTo(Math.max(w, xy[xy.length - 1].x), bottom);
    fillB.close();
    const fill = fillB.detachAndDelete();
    p.setColor(hex(ck, color, 0.12 * alpha));
    c.drawPath(fill, p);
    p.setStyle(ck.PaintStyle.Stroke);
    if (r.over) { p.setStrokeWidth(3.5); p.setColor(hex(ck, C.ink, 0.5 * alpha)); c.drawPath(stroke, p); }
    p.setStrokeWidth(a.hoverLine ? 2 : 1.5);
    p.setColor(hex(ck, color, alpha));
    c.drawPath(stroke, p);
    // Under the pointer the line brightens (Ardour), so a press is seen to grab it.
    if (a.hoverLine) { p.setStrokeWidth(1); p.setColor(hex(ck, C.white, 0.45 * alpha)); c.drawPath(stroke, p); }
    stroke.delete();
    fill.delete();
    // Points: dots, selected ones white with an accent ring; hidden when they would crowd each other.
    if (xy.length < w / 4) {
      for (const q of xy) {
        if (!q.id || q.x < -4 || q.x > w + 4) continue;
        const sel = a.sel.has(q.id), hov = a.hover === q.id;
        p.setStyle(ck.PaintStyle.Fill);
        p.setColor(hex(ck, sel ? C.white : color, alpha));
        c.drawCircle(q.x, q.y, hov ? 4.5 : 3.5, p);
        if (sel) {
          p.setStyle(ck.PaintStyle.Stroke);
          p.setStrokeWidth(1.5);
          p.setColor(hex(ck, scene.accent));
          c.drawCircle(q.x, q.y, 4.5, p);
        }
      }
    }
    p.setStyle(ck.PaintStyle.Fill);
  }

  /** A clip gain line with points (Clip View edits it): a thin line from -36 to +12 dB, as Clip View draws it, with dots on the points. */
  private drawGainLine(c: Canvas, pts: [number, number][], x0: number, x1: number, top: number, bottom: number, view: View, alpha: number) {
    if (!pts.length || bottom - top < 12) return;
    const ck = this.ck, p = this.paint;
    const y = (db: number) => bottom - ((Math.max(-36, Math.min(12, db)) + 36) / 48) * (bottom - top);
    const xy = pts.map(([t, db]): [number, number] => [this.x(view, t), y(db)]);
    const line = new ck.PathBuilder();
    line.moveTo(x0, xy[0][1]);
    for (const [px, py] of xy) line.lineTo(px, py);
    line.lineTo(x1, xy[xy.length - 1][1]);
    const path = line.detachAndDelete();
    p.setStyle(ck.PaintStyle.Stroke);
    p.setStrokeWidth(1);
    p.setColor(hex(ck, C.white, 0.7 * alpha));
    c.drawPath(path, p);
    path.delete();
    p.setStyle(ck.PaintStyle.Fill);
    for (const [px, py] of xy) if (px >= x0 && px <= x1) c.drawCircle(px, py, 2.5, p);
  }

  /** Selected time, as Live draws it: light blue, the grid's lines darker on it. */
  private drawSelTime(c: Canvas, s: number, e: number, y0: number, y1: number, view: View) {
    const ck = this.ck, p = this.paint;
    const a = this.x(view, s), b = this.x(view, e);
    p.setColor(hex(ck, C.selTime));
    c.drawRect(ck.LTRBRect(a, y0, b, y1), p);
    for (const g of this.grid) {
      if (g.t < s || g.t >= e) continue;
      const x = Math.round(this.x(view, g.t)) + 0.5;
      if (x <= a + 1) continue;
      p.setColor(hex(ck, C.ink, g.major ? 0.3 : 0.14));
      c.drawRect(ck.XYWHRect(x, y0, 1, y1 - y0), p);
    }
  }

  private drawClip(c: Canvas, clip: DrawClip, r: Row, x0: number, x1: number, view: View, sel: { s: number; e: number } | null = null) {
    const ck = this.ck, p = this.paint;
    const y0 = r.y + 3, y1 = r.y + r.h - 3;
    const lane = r.kind === "lane";
    // Clips that touch show the lane between them (Leo 2026-11-30, MIDI clip page option 6).
    if (x1 - x0 > 4) x0 += 1;
    const midi = !!clip.notes && !clip.dim;
    // The name bar's words: the name, then what's left of the bar for a note ("Quick copy") and the loop corner.
    const grey = !!clip.pending && !clip.loading; // no word on the audio at all
    const nx = Math.max(x0, 0); // the name stays at the visible left edge when the clip starts offscreen (C2)
    const corner = !!clip.loop && x1 - x0 >= LOOP_MIN;
    const note = clip.loading?.text ?? (clip.quick ? "Quick copy" : clip.alias ? "Alias" : clip.offers ?? ""), noteW = note ? this.width(note, this.smallFont) + 12 : 0;
    // The note sits at the visible right end, so a clip running off the screen still says it.
    const xr = Math.min(x1, view.width) - (corner && x1 <= view.width ? LOOP_GRAB : 0);
    const room = xr - nx - 12, nameRoom = note && room - noteW > 40 ? room - noteW : room;
    const name = grey ? `Waiting for audio · ${clip.name}` : clip.name;
    // A MIDI clip's name that doesn't fit wraps between words, its name bar a line taller each (option 4).
    const lines = midi && !lane ? this.wrapWords(name, nameRoom, Math.min(3, 1 + Math.floor((y1 - y0 - CLIP_HEAD - 16) / NAME_LINE))) : [name];
    const head = lane ? 0 : CLIP_HEAD + NAME_LINE * (lines.length - 1);
    clip.head = head; // the hit test's name bar
    const rect = ck.LTRBRect(x0, y0, x1, y1);
    const rr = ck.RRectXY(rect, 2, 2);
    p.setStyle(ck.PaintStyle.Fill);
    const a = clip.muted ? 0.4 : 1;
    c.save();
    c.clipRRect(rr, ck.ClipOp.Intersect, true);
    if (clip.top) { p.setColor(hex(ck, C.track)); c.drawRect(rect, p); } // hides what it covers
    if (clip.loading && !clip.dim) {
      p.setColor(hex(ck, clip.color, 0.3 * a));
      c.drawRect(rect, p);
      const done = clip.loading.done ?? 0;
      if (done > 0) { p.setColor(hex(ck, clip.color, a)); c.drawRect(ck.LTRBRect(x0, y0, x0 + (x1 - x0) * done, y1), p); }
    } else if (clip.pending) {
      p.setColor(hex(ck, C.section));
      c.drawRect(rect, p);
      p.setColor(hex(ck, C.marker));
      // Only the stripes that reach the view, on the clip's own 12 px phase.
      const h = y1 - y0, first = Math.floor(x0 / 12) * 12 - h, from = first + Math.max(0, Math.ceil((-h - 12 - first) / 12)) * 12;
      for (let x = from; x < Math.min(x1, view.width + 12); x += 12) {
        const path = this.poly([x, y1, x + 6, y1, x + 6 + (y1 - y0), y0, x + (y1 - y0), y0]);
        c.drawPath(path, p);
        path.delete();
      }
    } else {
      // Leo's pick (look D, 2026-10-27): as Ableton, a light clip in the
      // track color with a dark waveform. Take lanes stay dim.
      // Solid, with the bar and beat lines over it as in Live (Leo 2026-10-28, "i like this contrast").
      // MIDI clips (Leo 2026-11-30, look 2 of the MIDI clip page): a dark shade of the track color under
      // the name bar, the notes light in the track color, as Bitwig and Logic draw them.
      p.setColor(midi ? hex(ck, midiBody(clip.color), a) : hex(ck, clip.color, (clip.dim ? 0.1 : 1) * a));
      c.drawRect(rect, p);
      if (!clip.dim) {
        for (const g of this.grid) {
          if (g.t < clip.s || g.t >= clip.e) continue;
          const x = Math.round(this.x(view, g.t)) + 0.5;
          if (x <= x0 + 1) continue;
          p.setColor(midi ? hex(ck, C.white, (g.major ? 0.13 : 0.06) * a) : hex(ck, C.ink, (g.major ? 0.22 : 0.1) * a));
          c.drawRect(ck.XYWHRect(x, y0 + head, 1, y1 - y0 - head), p);
        }
      }
      // Selected (the clip, or the part of it in my range): the body turns Live's light blue; the name bar keeps its color.
      if (sel && !clip.dim) this.drawSelTime(c, sel.s, sel.e, y0 + head, y1, view);
    }
    for (const h of clip.highlights ?? []) {
      p.setColor(hex(ck, clip.color, 0.3));
      c.drawRect(ck.LTRBRect(this.x(view, h.s), y0, this.x(view, h.e), y1), p);
    }
    if (clip.notes) {
      // MIDI: each note a bar at its pitch, the clip's own range of pitches filling the body (Live), rows up to
      // 8 px with a pixel between them; each note as strong as its velocity (option 3); a dotted line with a
      // notch at the top and bottom where the clip's loop starts over (option 5).
      let lo = 127, hi = 0;
      for (const n of clip.notes) { lo = Math.min(lo, n.p); hi = Math.max(hi, n.p); }
      const top = y0 + head + 3, bottom = y1 - 3, rows = Math.max(1, hi - lo + 1);
      const rh = Math.max(1, Math.min(8, (bottom - top) / rows)), first = top + (bottom - top - rows * rh) / 2;
      const nh = rows > 1 && rh >= 3 ? rh - 1 : rh;
      const marks = (ink: string) => {
        const yt = y0 + head;
        for (const t of clip.repeats ?? []) {
          const x = Math.round(this.x(view, t)) + 0.5;
          if (x <= x0 + 1 || x >= x1 - 1 || x < -4 || x > view.width + 4) continue;
          p.setColor(hex(ck, ink, 0.55 * a));
          for (let y = yt; y < y1; y += 4) c.drawRect(ck.XYWHRect(x - 0.5, y, 1, Math.min(2, y1 - y)), p);
          const notch = (y: number, dy: number) => { const path = this.poly([x - 3.5, y, x + 3.5, y, x, y + dy]); c.drawPath(path, p); path.delete(); };
          p.setColor(hex(ck, ink, 0.6 * a));
          notch(yt, 4);
          notch(y1, -4);
        }
      };
      const bars = (ink: string, alpha: number) => {
        for (const n of clip.notes!) {
          const nx0 = Math.max(x0, this.x(view, n.s)), nx1 = Math.min(x1, this.x(view, n.e));
          if (nx1 < 0 || nx0 > view.width || nx1 <= nx0) continue;
          // Soft notes faint, hard ones full, in steps of 5% (a color each).
          const strength = clip.dim ? 1 : Math.round((0.2 + 0.8 * (n.v / 127) ** 2) * 20) / 20;
          p.setColor(hex(ck, ink, alpha * strength));
          c.drawRect(ck.XYWHRect(nx0, first + (hi - n.p) * rh, Math.max(1, nx1 - nx0 - 1), nh), p);
        }
      };
      if (!clip.dim) marks(C.white);
      // Light in the track color on the dark body; take lanes keep the faint ink.
      if (clip.dim) bars(dark(clip.color) ? C.white : C.ink, 0.4);
      else bars(midiNote(clip.color), a);
      // Under my selection the body is Live's light blue: the notes and marks there are dark ink, as on audio clips.
      if (sel && !clip.dim) {
        c.save();
        c.clipRect(ck.LTRBRect(this.x(view, sel.s), y0 + head, this.x(view, sel.e), y1), ck.ClipOp.Intersect, false);
        marks(C.ink);
        bars(C.ink, 0.8 * a);
        c.restore();
      }
    }
    const wave = this.wavePath(clip, x0, x1 - x0, y1 - y0 - head, view);
    if (wave) {
      const { e, sx } = wave, { outer, inner, hot, mids, line, o } = e;
      // A new sample-line path costs most on its first draw (the GPU's triangles are made then): timed, for the build budget.
      const first = line && !e.drawn, t0 = first ? performance.now() : 0;
      // Dark on the clip, light on the darkest track colors (indigo velvet).
      const ink = clip.dim ? clip.color : dark(clip.color) && !(sel && sel.s <= clip.s && sel.e >= clip.e) ? C.white : C.ink;
      // The sample line's pieces on screen (in the shape's own x, before the stretch).
      const tx = Math.round((x0 + o * sx) * this.dpr) / this.dpr, s0 = -tx / sx, s1 = (view.width - tx) / sx;
      const on = e.parts.filter((q) => q.x1 >= s0 && q.x0 <= s1);
      const fill = (sh: Shape | "outer" | "inner") => {
        if (sh === "outer" || sh === "inner") { for (const q of on) fill(q[sh]); return; }
        if (sh instanceof ck.Path) c.drawPath(sh, p);
        else if (sh) c.drawVertices(sh, ck.BlendMode.Modulate, p);
      };
      // Antialiased, a sample line of tens of thousands of points cost the
      // GPU's triangles on every frame, about 10 ms a clip (2026-10-29). The
      // light fill is triangles under the line; with a few samples a pixel
      // (`dense`) the line is triangles too, a column per device pixel as the
      // zoomed-out columns are. Fewer samples than pixels, the line is a
      // smooth antialiased curve.
      const paint = (light: number, solid: number) => {
        p.setColor(hex(ck, ink, light));
        fill(line ? "outer" : outer);
        p.setColor(hex(ck, ink, solid));
        if (line && !e.dense) { p.setStyle(ck.PaintStyle.Stroke); p.setStrokeWidth(1.5 / sx); }
        fill(line ? "inner" : inner);
        p.setStyle(ck.PaintStyle.Fill);
      };
      c.save();
      // On whole device pixels, so the columns' edges are sharp.
      c.translate(tx, Math.round((y0 + head) * this.dpr) / this.dpr);
      c.scale(sx, 1);
      // A center line through the clip (Ardour's zero line), so silence reads as a line rather than nothing.
      const u0 = (Math.max(x0, 0) - x0) / sx - o, u1 = (Math.min(x1, view.width) - x0) / sx - o;
      if (u1 > u0) {
        p.setColor(hex(ck, ink, (clip.dim ? 0.15 : 0.3) * a));
        for (const m of mids) c.drawRect(ck.LTRBRect(u0, m - 0.5, u1, m + 0.5), p);
      }
      paint((clip.dim ? 0.2 : 0.45) * a, (clip.dim ? 0.4 : 1) * a);
      for (const h of clip.highlights ?? []) {
        c.save();
        c.clipRect(ck.LTRBRect((this.x(view, h.s) - x0) / sx - o, 0, (this.x(view, h.e) - x0) / sx - o, y1 - y0), ck.ClipOp.Intersect, false);
        paint(0.6, 1);
        c.restore();
      }
      if (hot) { p.setColor(hex(ck, C.red, a)); c.drawVertices(hot, ck.BlendMode.Modulate, p); }
      c.restore();
      e.drawn = true;
      if (first && e.pts > 200) this.lineMsPerPt = this.lineMsPerPt * 0.7 + ((performance.now() - t0) / e.pts) * 0.3;
    }
    if (clip.wave?.line && !lane) this.drawGainLine(c, clip.wave.line.pts, x0, x1, y0 + head, y1, view, a);
    if (clip.fade && !lane) this.drawFades(c, clip.fade, x0, x1, y0 + head, y1, view.pxPerTick);
    const fadeHandles = () => { if (clip.fade && !lane) this.drawFades(c, clip.fade, x0, x1, y0 + head, y1, view.pxPerTick, true, clip.color); };
    if (head) {
      p.setColor(grey ? hex(ck, C.ctl) : hex(ck, clip.color, clip.muted ? 0.35 : 1));
      c.drawRect(ck.LTRBRect(x0, y0, x1, y0 + head), p);
      // A hairline under the name: the body is now nearly the name bar's color (look D).
      if (!grey && !clip.dim) { p.setColor(hex(ck, C.ink, 0.25)); c.drawRect(ck.LTRBRect(x0, y0 + head - 1 / this.dpr, x1, y0 + head), p); }
      const ink = grey || clip.muted || dark(clip.color) ? C.text : C.ink;
      // How far the audio is, or "Quick copy", at the name bar's right end (before the loop corner).
      p.setColor(hex(ck, ink));
      lines.forEach((l, i) => this.text(c, l, nx + 6, y0 + 11 + i * NAME_LINE, nameRoom, this.smallFont));
      if (note && room - noteW > 40) this.text(c, note, xr - 6 - noteW + 12, y0 + 11, noteW, this.smallFont);
      if (corner) this.drawLoopCorner(c, x1, y0, ink);
    } else if (!clip.highlights?.length) {
      p.setColor(hex(ck, C.text, 0.75));
      this.text(c, clip.name, nx + 6, y0 + 12, x1 - nx - 12, this.font);
    }
    for (const h of clip.highlights ?? []) {
      const hx = Math.max(x0, this.x(view, h.s)) + 4;
      const label = h.label;
      const tw = this.width(label, this.smallFont) + 20;
      p.setColor(hex(ck, C.ink, 0.85));
      c.drawRRect(ck.RRectXY(ck.XYWHRect(hx, y0 + 3, tw, 15), 2, 2), p);
      p.setColor(hex(ck, C.green));
      c.drawCircle(hx + 8, y0 + 10.5, 3, p);
      p.setColor(hex(ck, C.text));
      this.text(c, label, hx + 15, y0 + 14, tw, this.smallFont);
    }
    c.restore();
    fadeHandles(); // outside the clip's bounds, so a handle at its very edge isn't cut in half
    if (clip.ring) {
      p.setStyle(ck.PaintStyle.Stroke);
      p.setStrokeWidth(2);
      p.setColor(hex(ck, clip.ring));
      c.drawRRect(ck.RRectXY(ck.LTRBRect(x0 + 1, y0 + 1, x1 - 1, y1 - 1), 2, 2), p);
      p.setStyle(ck.PaintStyle.Fill);
    }
    if (clip.tag) {
      const tw = this.width(clip.tag.text, this.smallFont) + 12;
      p.setColor(hex(ck, clip.tag.color));
      c.drawRRect(ck.RRectXY(ck.XYWHRect(x1 - tw, y0, tw, 15), 2, 2), p);
      p.setColor(hex(ck, C.ink));
      this.text(c, clip.tag.text, x1 - tw + 6, y0 + 11, tw, this.smallFont);
    }
  }

  /**
   * `text` in lines of at most `room` px, broken between words (Leo: wrap, never "…"), at most `max` lines:
   * the last one takes the rest (and only it can still end in "…", when a single word is wider than the clip).
   */
  private wrapWords(text: string, room: number, max: number): string[] {
    if (max <= 1 || this.width(text, this.smallFont) <= room) return [text];
    const words = text.split(" "), lines: string[] = [];
    let cur = "";
    for (const [i, w] of words.entries()) {
      const t = cur ? `${cur} ${w}` : w;
      if (!cur || this.width(t, this.smallFont) <= room) { cur = t; continue; }
      lines.push(cur);
      if (lines.length === max - 1) { cur = words.slice(i).join(" "); break; }
      cur = w;
    }
    lines.push(cur);
    return lines;
  }

  /** The loop corner: a hairline and a circular arrow at the name bar's right end, always shown so it can be found (no hover-only parts). */
  private drawLoopCorner(c: Canvas, x1: number, y0: number, ink: string) {
    const ck = this.ck, p = this.paint;
    p.setColor(hex(ck, ink, 0.25));
    c.drawRect(ck.LTRBRect(x1 - LOOP_GRAB, y0 + 3, x1 - LOOP_GRAB + 1 / this.dpr, y0 + CLIP_HEAD - 3), p);
    const cx = x1 - LOOP_GRAB / 2, cy = y0 + 7.5, r = 3.5;
    const b = new ck.PathBuilder();
    for (let i = 0; i <= 12; i++) {
      const a = ((-40 + i * 25) * Math.PI) / 180;
      if (i) b.lineTo(cx + r * Math.cos(a), cy + r * Math.sin(a)); else b.moveTo(cx + r * Math.cos(a), cy + r * Math.sin(a));
    }
    const arc = b.detachAndDelete();
    p.setColor(hex(ck, ink, 0.85));
    p.setStyle(ck.PaintStyle.Stroke);
    p.setStrokeWidth(1);
    c.drawPath(arc, p);
    arc.delete();
    p.setStyle(ck.PaintStyle.Fill);
    // The arrow's head at the arc's end, pointing along it.
    const a = (260 * Math.PI) / 180, ex = cx + r * Math.cos(a), ey = cy + r * Math.sin(a);
    const tx = -Math.sin(a), ty = Math.cos(a), nx = Math.cos(a), ny = Math.sin(a);
    const head = this.poly([ex + tx * 2.5, ey + ty * 2.5, ex + nx * 2, ey + ny * 2, ex - nx * 2, ey - ny * 2]);
    c.drawPath(head, p);
    head.delete();
  }

  // SkImages of the filmstrip's pictures, by bitmap; the least recently drawn go first past ~32 MB.
  private thumbImages = new Map<ImageBitmap, import("canvaskit-wasm").Image | null>();
  private thumbImagePixels = 0;
  private drawPicture(c: Canvas, pic: PictureDraw, r: Row | undefined, view: View) {
    if (!r) return;
    const ck = this.ck, p = this.paint, w = view.width;
    const x0 = Math.max(0, this.x(view, pic.s)), x1 = Math.min(w, this.x(view, pic.e));
    const top = r.y + 3, bottom = r.y + r.h - 3, stripTop = top + CLIP_HEAD;
    p.setStyle(ck.PaintStyle.Fill);
    if (pic.text) {
      // Not linked here: hatching, and what to do in words (the header has the buttons).
      p.setColor(hex(ck, C.section));
      c.drawRect(ck.LTRBRect(0, top, w, bottom), p);
      p.setColor(hex(ck, C.ctl));
      c.drawRect(ck.LTRBRect(0, top, w, top + CLIP_HEAD), p);
      p.setColor(hex(ck, C.text));
      this.text(c, pic.text, 6, top + 11, w - 12, this.smallFont);
      return;
    }
    if (x1 <= x0) return;
    p.setColor(hex(ck, C.line));
    c.drawRect(ck.LTRBRect(x0, top, x1, bottom), p);
    // Tiles from the first frame, each as wide as the picture is at this height. Each picture is made at
    // the tile's size in device pixels and drawn on whole device pixels, so it stays sharp at 2x.
    const h = bottom - stripTop, tw = Math.max(16, h * pic.aspect), tt = tw / view.pxPerTick;
    // drawLanes translates by RULER_H - scrollY (not always whole pixels): snap in screen space, draw in lane space.
    const d = this.dpr, o = (RULER_H - view.scrollY) * d;
    // The size asked for doesn't depend on the offset, so scrolling never asks for the frames again (the clip trims a spare pixel).
    const dy = Math.round(stripTop * d + o) - o, dh = Math.max(1, Math.round(h * d)), dw = Math.max(1, Math.round((tw - 1) * d));
    const first = Math.max(0, Math.floor((view.scrollTick - pic.s) / tt));
    c.save();
    c.clipRect(ck.LTRBRect(x0, top, x1, bottom), ck.ClipOp.Intersect, false);
    for (let k = first; ; k++) {
      const tick = pic.s + k * tt, x = this.x(view, tick);
      if (x > x1 || tick > pic.e) break;
      const b = pic.thumb(tick, dw, dh);
      if (!b) continue;
      let img = this.thumbImages.get(b);
      if (img === undefined) {
        try { img = ck.MakeImageFromCanvasImageSource(b); } catch { img = null; }
        if (img) this.thumbImagePixels += img.width() * img.height();
        while ((this.thumbImagePixels > 8_000_000 || this.thumbImages.size > 1000) && this.thumbImages.size) {
          const [k0, old] = this.thumbImages.entries().next().value!;
          this.thumbImagePixels -= old ? old.width() * old.height() : 0;
          old?.delete(); this.thumbImages.delete(k0);
        }
      } else this.thumbImages.delete(b);
      this.thumbImages.set(b, img);
      if (img) c.drawImageRect(img, ck.XYWHRect(0, 0, img.width(), img.height()), ck.XYWHRect(Math.round(x * d) / d, dy / d, dw / d, dh / d), p);
    }
    // Cut marks.
    p.setColor(hex(ck, C.yellow));
    for (const t of pic.cuts) {
      const x = this.x(view, t);
      if (x >= x0 - 1 && x <= x1 + 1) c.drawRect(ck.XYWHRect(Math.round(x) - 1, stripTop, 2, h), p);
    }
    c.restore();
    p.setColor(hex(ck, C.rulerText));
    c.drawRect(ck.LTRBRect(x0, top, x1, top + CLIP_HEAD), p);
  }

  /** A 6 x 9 px padlock in 1 px lines, its top left at x, y. */
  private drawLock(c: Canvas, x: number, y: number, color: string) {
    const ck = this.ck, p = this.paint;
    p.setColor(hex(ck, color));
    p.setStyle(ck.PaintStyle.Stroke);
    p.setStrokeWidth(1);
    c.drawRect(ck.LTRBRect(x + 0.5, y + 4.5, x + 6.5, y + 9.5), p);
    const shackle = this.poly([x + 1.5, y + 4.5, x + 1.5, y + 1.5, x + 2.5, y + 0.5, x + 4.5, y + 0.5, x + 5.5, y + 1.5, x + 5.5, y + 4.5], false);
    c.drawPath(shackle, p);
    shackle.delete();
    p.setStyle(ck.PaintStyle.Fill);
  }
  /**
   * Bars locked from Claude, seen where they matter (critics' rec 5): a faint shade down every track under the
   * ruler, edges at both ends, and a padlock on the ruler's bar numbers at the lock's start.
   */
  private drawPlanLocks(c: Canvas, scene: Scene, view: View) {
    const locks = scene.plan?.locks;
    if (!locks?.length) return;
    const ck = this.ck, p = this.paint, w = view.width;
    p.setStyle(ck.PaintStyle.Fill);
    for (const l of locks) {
      const x0 = Math.round(this.x(view, l.s)), x1 = Math.round(this.x(view, l.e));
      if (x1 < 0 || x0 > w) continue;
      p.setColor(hex(ck, C.text, 0.05)); c.drawRect(ck.LTRBRect(x0, RULER_H, x1, view.height), p);
      p.setColor(hex(ck, C.text, 0.25)); c.drawRect(ck.XYWHRect(x0, RULER_H, 1, view.height - RULER_H), p); c.drawRect(ck.XYWHRect(x1 - 1, RULER_H, 1, view.height - RULER_H), p);
      // The padlock, in the markers strip (clear of the bar numbers): a 7×5 body under a 5 px shackle.
      const lx = Math.max(x0, 0) + 4, ly = MARKERS_H - 8;
      p.setColor(hex(ck, C.text2)); c.drawRect(ck.XYWHRect(lx, ly, 7, 5), p);
      p.setStyle(ck.PaintStyle.Stroke); p.setStrokeWidth(1);
      c.drawRect(ck.XYWHRect(lx + 1.5, ly - 3.5, 4, 4), p);
      p.setStyle(ck.PaintStyle.Fill);
    }
  }
  private drawRuler(c: Canvas, scene: Scene, view: View) {
    const ck = this.ck, p = this.paint, w = view.width;
    p.setStyle(ck.PaintStyle.Fill);
    p.setColor(hex(ck, C.ruler));
    c.drawRect(ck.XYWHRect(0, 0, w, MARKERS_H), p);
    // The bar numbers and the play strip are lighter than the lanes, with the grid's lines through the play strip, as in Live (Leo 2026-10-28).
    p.setColor(hex(ck, C.rulerBars));
    c.drawRect(ck.XYWHRect(0, MARKERS_H, w, BARS_END - MARKERS_H), p);
    p.setColor(hex(ck, C.rulerPlay));
    c.drawRect(ck.XYWHRect(0, BARS_END, w, RULER_H - BARS_END), p);
    const t1 = view.scrollTick + w / view.pxPerTick;
    for (const g of this.grid) {
      p.setColor(hex(ck, g.bar ? C.rulerLine : C.rulerBeat));
      c.drawRect(ck.XYWHRect(Math.round(this.x(view, g.t)), BARS_END, 1, RULER_H - BARS_END), p);
    }
    p.setColor(hex(ck, C.line));
    c.drawRect(ck.XYWHRect(0, RULER_H - 1, w, 1), p);

    // Timecode along the play strip when the project has a picture (video design A), under the loop brace.
    if (scene.rulerTc) {
      for (const m of scene.rulerTc(view.scrollTick, t1, 96 / view.pxPerTick)) {
        const x = Math.round(this.x(view, m.tick)) + 0.5;
        p.setColor(hex(ck, C.yellow, 0.35));
        c.drawRect(ck.XYWHRect(x, BARS_END + 2, 1, RULER_H - BARS_END - 4), p);
        p.setColor(hex(ck, C.yellow, 0.85));
        this.text(c, m.label, x + 4, RULER_H - 5, Infinity, this.smallFont);
      }
    }
    // Loop brace (local, PUX-76) in the play strip, as Live draws it: a bar
    // with a triangle at each end and its length inside.
    if (scene.loop.e > scene.loop.s) {
      const a = this.x(view, scene.loop.s), b = this.x(view, scene.loop.e), top = BARS_END + 3, h = RULER_H - BARS_END - 7;
      // Live's brace: a dark outline with hollow triangles, filled light blue while the loop is on (Leo 2026-10-28), grey while off.
      const on = scene.loop.on && !scene.loopWait;
      p.setColor(hex(ck, on ? C.selTime : C.rulerBars));
      c.drawRect(ck.LTRBRect(a, top, b, top + h), p);
      p.setStyle(ck.PaintStyle.Stroke);
      p.setStrokeWidth(1);
      p.setColor(hex(ck, C.line));
      c.drawRect(ck.LTRBRect(Math.round(a) + 0.5, top + 0.5, Math.round(b) - 0.5, top + h - 0.5), p);
      if (b - a >= 2 * h) {
        const t = h - 4, tl = this.poly([a + 2, top + 2, a + 2 + t * 0.7, top + 2 + t / 2, a + 2, top + 2 + t]);
        const tr = this.poly([b - 2, top + 2, b - 2 - t * 0.7, top + 2 + t / 2, b - 2, top + 2 + t]);
        c.drawPath(tl, p); c.drawPath(tr, p);
        tl.delete(); tr.delete();
      }
      p.setStyle(ck.PaintStyle.Fill);
      // Whole bars in words, otherwise bars.beats.sixteenths as in the toolbar's Length.
      // Waiting for Session clips says so in the brace, not only by its color (no hover-only states).
      const len = loopLabel(scene), wait = `${len} · waits for Session clips`;
      const label = scene.loopWait && b - a > this.width(wait, this.smallFont) + 4 * h ? wait : len;
      const lw = this.width(label, this.smallFont);
      if (b - a > lw + 4 * h) {
        p.setColor(hex(ck, on ? C.ink : C.rulerText));
        this.text(c, label, (a + b - lw) / 2, top + h - 2.5, Infinity, this.smallFont);
      }
    }
    // Bar numbers, as Live draws them: a numbered place gets a short hooked tick, the other bars a notch at the bottom.
    // Each signature numbers its own bars, every bar or every few as the zoom allows; zoomed in, the beats and
    // sixteenths inside them too ("3.1.3"), and the place at the left edge stays there, so the ruler always says where it is.
    const sigs = (scene.map?.sigStarts() ?? [{ bar: 0, tick: 0, n: 0, d: 0 }]).map((sg) => scene.map
      ? { bar: sg.bar, tick: sg.tick, tpb: barTicks(sg.n, sg.d), beat: (PPQ * 4) / sg.d }
      : { bar: 0, tick: 0, tpb: scene.ticksPerBar, beat: scene.ticksPerBeat });
    p.setColor(hex(ck, C.rulerTick));
    sigs.forEach((sg, i) => {
      const end = Math.min(sigs[i + 1]?.tick ?? Infinity, t1 + 1);
      for (let t = sg.tick + Math.max(0, Math.ceil((view.scrollTick - sg.tick) / sg.tpb)) * sg.tpb; t < end; t += sg.tpb)
        c.drawRect(ck.XYWHRect(Math.round(this.x(view, t)), BARS_END - 2, 1, 2), p);
    });
    const { marks, held } = rulerMarks(sigs, view.scrollTick, t1, view.pxPerTick, (s) => this.width(s, this.smallFont));
    const taken: [number, number][] = [];
    for (const m of marks) {
      const x = Math.round(this.x(view, m.t));
      p.setColor(hex(ck, C.rulerTick));
      c.drawRect(ck.XYWHRect(x, BARS_END - 8, 1, 8), p);
      c.drawRect(ck.XYWHRect(x, BARS_END - 8, 3, 1), p);
      p.setColor(hex(ck, C.rulerText));
      this.text(c, m.text, x + 5, BARS_END - 3, Infinity, this.smallFont);
      taken.push([x, x + 5 + this.width(m.text, this.smallFont)]);
    }
    if (held && held.t < view.scrollTick) {
      // Pushed off to the left by the next number as it comes in, like a list's sticky heading.
      const hw = this.width(held.text, this.smallFont), next = marks.length ? Math.round(this.x(view, marks[0].t)) : Infinity;
      const hx = Math.min(5, next - hw - 10);
      if (hx + hw > 0) {
        p.setColor(hex(ck, C.rulerText));
        this.text(c, held.text, hx, BARS_END - 3, Infinity, this.smallFont);
        taken.push([hx, hx + hw]);
      }
    }
    // Zoomed in past the sixteenths (the super zoom): the song time.
    if (this.finest * view.pxPerTick > w / 2 && scene.bpm > 0) {
      const rate = scene.map?.rate ?? 48_000;
      const msAt = (t: number) => scene.map ? (scene.map.frameAt(t) / rate) * 1000 : (t * 60_000) / (scene.bpm * PPQ);
      const tickOf = (ms: number) => scene.map ? scene.map.tickAt((ms / 1000) * rate) : (ms * scene.bpm * PPQ) / 60_000;
      const pxPerMs = view.width / Math.max(1e-9, msAt(t1) - msAt(view.scrollTick));
      const stepMs = [0.1, 0.2, 0.5, 1, 2, 5, 10, 20, 50, 100].find((s) => s * pxPerMs >= 90) ?? 100;
      const dec = stepMs < 1 ? 4 : 3;
      for (let i = Math.floor(msAt(view.scrollTick) / stepMs); ; i++) {
        const ms = i * stepMs, x = this.x(view, tickOf(ms));
        if (x > w) break;
        if (ms < 0) continue;
        const label = `${Math.floor(ms / 60_000)}:${((ms % 60_000) / 1000).toFixed(dec).padStart(dec + 3, "0")}`, lx = Math.round(x) + 5, lw = this.width(label, this.smallFont);
        if (taken.some(([a, b]) => lx - 5 < b + 8 && lx + lw > a - 8)) continue; // the bar numbers come first
        p.setColor(hex(ck, C.rulerTick));
        c.drawRect(ck.XYWHRect(Math.round(x), BARS_END - 8, 1, 8), p);
        c.drawRect(ck.XYWHRect(Math.round(x), BARS_END - 8, 3, 1), p);
        p.setColor(hex(ck, C.rulerText));
        this.text(c, label, lx, BARS_END - 3, Infinity, this.smallFont);
      }
    }
    // Markers (PUX-77) as pills.
    // The first nine carry their number: that key jumps there (Pro Tools' memory locations).
    // A name another DAW made up ("Untitled", "Marker 3") isn't drawn: the number says as much (Leo, 2026-10-28).
    scene.markers.forEach((m, i) => {
      const { x, tw, name, num, lw, nw } = this.pill(scene, view, i);
      if (x > w || x + tw < 0) return;
      // A colored section (Pro Tools' marker colors) has dark words on its color.
      p.setColor(hex(ck, m.color ?? C.marker));
      c.drawRRect(ck.RRectXY(ck.XYWHRect(x + 1, 2, tw, 14), 2, 2), p);
      if (m.time) this.drawLock(c, x + 7, 4, m.color ? C.ink : C.text2);
      if (num) { p.setColor(hex(ck, m.color ? C.ink : C.text2, m.color ? 0.7 : 1)); this.text(c, num, x + 7 + lw, 13, Infinity, this.smallFont); }
      if (name) { p.setColor(hex(ck, m.color ? C.ink : C.text)); this.text(c, name, x + 7 + lw + nw, 13, Infinity, this.smallFont); }
    });
    // My range's ends as small blue flags at the top of the bar numbers (Pro Tools' selection markers); they drag.
    if (scene.range && scene.range.e > scene.range.s) {
      p.setColor(hex(ck, C.accent));
      for (const [t, dir] of [[scene.range.s, 1], [scene.range.e, -1]] as const) {
        const x = Math.round(this.x(view, t)) - (dir < 0 ? 1 : 0);
        if (x < -8 || x > w + 8) continue;
        c.drawRect(ck.XYWHRect(x, MARKERS_H, 1, BARS_END - MARKERS_H), p);
        const tri = this.poly([x + (dir > 0 ? 0 : 1), MARKERS_H, x + dir * 7 + (dir > 0 ? 1 : 0), MARKERS_H, x + (dir > 0 ? 0 : 1), MARKERS_H + 7]);
        c.drawPath(tri, p);
        tri.delete();
      }
    }
    // Dropouts: a yellow line down the play strip with a small peak at its foot, so you can play the spot again.
    if (scene.drops?.length) {
      p.setColor(hex(ck, C.yellow));
      for (const d of scene.drops) {
        const x = Math.round(this.x(view, d.tick));
        if (x < -4 || x > w + 4) continue;
        c.drawRect(ck.XYWHRect(x, BARS_END, 1, RULER_H - 1 - BARS_END), p);
        const tri = this.poly([x - 3, RULER_H - 1, x + 4, RULER_H - 1, x + 0.5, RULER_H - 6]);
        c.drawPath(tri, p);
        tri.delete();
      }
    }
    // Others' playheads on the ruler only (PUX-44).
    for (const o of scene.others) {
      const x = this.x(view, o.tick);
      if (x < 0 || x > w) continue;
      p.setColor(hex(ck, o.color));
      c.drawRect(ck.XYWHRect(x, MARKERS_H, 2, RULER_H - MARKERS_H), p);
      c.drawRRect(ck.RRectXY(ck.XYWHRect(x + 3, MARKERS_H, 11, 11), 5.5, 5.5), p);
      p.setColor(hex(ck, C.ink));
      this.text(c, o.initial, x + 5, MARKERS_H + 9, Infinity, this.smallFont);
    }
  }

  /** Where a section's pill sits on the ruler and what it says. */
  private pill(scene: Scene, view: View, i: number) {
    const m = scene.markers[i], x = this.x(view, m.tick);
    const name = madeUpName(m.name) ? "" : m.name;
    const num = i < 9 || !name ? String(i + 1) : "", nw = num ? this.width(num, this.smallFont) + (name ? 5 : 0) : 0;
    // Locked to its time (Logic's Lock SMPTE Position): a padlock before the number.
    const lw = m.time ? 9 : 0;
    return { x, tw: lw + nw + this.width(name, this.smallFont) + 12, name, num, lw, nw };
  }
  /** The section whose pill is under x on the section strip (the one drawn on top), or -1. */
  markerAt(scene: Scene, view: View, x: number): number {
    for (let i = scene.markers.length - 1; i >= 0; i--) {
      const p = this.pill(scene, view, i);
      if (x >= p.x - 2 && x <= p.x + 1 + p.tw) return i;
    }
    return -1;
  }

  private drawOverlay(c: Canvas, scene: Scene, view: View) {
    const ck = this.ck, p = this.paint;
    p.setStyle(ck.PaintStyle.Fill);
    // Each section starts with a faint line down the tracks, in its color.
    {
      const last = scene.rows[scene.rows.length - 1];
      const bottom = Math.min(view.height, last ? rowTop(view, last) + last.h : RULER_H);
      for (const m of scene.markers) {
        const x = Math.round(this.x(view, m.tick));
        if (x < 0 || x > view.width || bottom <= RULER_H) continue;
        p.setColor(hex(ck, m.color ?? C.text3, m.color ? 0.45 : 0.3));
        c.drawRect(ck.XYWHRect(x + 1, RULER_H, 1, bottom - RULER_H), p);
      }
    }
    // The loop, while on: a dark line down the tracks at each end, no tint (as in Live, Leo 2026-10-28).
    const lastRow = scene.rows[scene.rows.length - 1];
    const contentBottom = Math.min(view.height, lastRow ? rowTop(view, lastRow) + lastRow.h : RULER_H - view.scrollY);
    if (scene.loop.on && !scene.loopWait && scene.loop.e > scene.loop.s && contentBottom > RULER_H) {
      const a = this.x(view, scene.loop.s), b = this.x(view, scene.loop.e);
      p.setColor(hex(ck, C.line, 0.9));
      c.drawRect(ck.LTRBRect(Math.round(a), RULER_H, Math.round(a) + 1, contentBottom), p);
      c.drawRect(ck.LTRBRect(Math.round(b) - 1, RULER_H, Math.round(b), contentBottom), p);
    }
    // Crossfades: across the edit, the clip before fading out and the one after fading in (Pro Tools' X).
    for (const xf of scene.xfades ?? []) {
      const r = scene.rows[xf.row];
      if (!r) continue;
      const a = this.x(view, xf.s), b = Math.max(a + 2, this.x(view, xf.e));
      const top = rowTop(view, r) + 3 + CLIP_HEAD, bottom = rowTop(view, r) + r.h - 3;
      if (b < 0 || a > view.width || bottom <= Math.max(RULER_H, top)) continue;
      c.save();
      c.clipRect(ck.LTRBRect(0, RULER_H, view.width, view.height), ck.ClipOp.Intersect, false);
      p.setColor(hex(ck, C.ink, 0.35));
      c.drawRect(ck.LTRBRect(a, top, b, bottom), p);
      p.setStyle(ck.PaintStyle.Stroke); p.setStrokeWidth(1.25); p.setColor(ck.Color4f(1, 1, 1, 0.85));
      for (const rising of [true, false]) {
        const line = new ck.PathBuilder();
        for (let i = 0; i <= 24; i++) {
          const u = i / 24, px = a + (b - a) * u, py = bottom - fadeAt(u, rising, xf.lin ? "lin" : "eqp") * (bottom - top);
          if (i) line.lineTo(px, py); else line.moveTo(px, py);
        }
        const path = line.detachAndDelete();
        c.drawPath(path, p);
        path.delete();
      }
      p.setStyle(ck.PaintStyle.Fill);
      c.restore();
    }
    // Strip Silence's preview (Pro Tools): the audio that goes is dark, each piece that stays is outlined.
    if (scene.strip?.length) {
      c.save();
      c.clipRect(ck.LTRBRect(0, RULER_H, view.width, view.height), ck.ClipOp.Intersect, false);
      for (const b of scene.strip) {
        const r = scene.rows[b.row];
        if (!r) continue;
        const a = Math.round(this.x(view, b.s)), e = Math.max(a + 1, Math.round(this.x(view, b.e)));
        const top = RULER_H + r.y - view.scrollY + 3, bottom = RULER_H + r.y + r.h - view.scrollY - 3;
        if (e < 0 || a > view.width || bottom <= RULER_H) continue;
        if (b.keep) {
          p.setStyle(ck.PaintStyle.Stroke); p.setStrokeWidth(1); p.setColor(ck.Color4f(1, 1, 1, 0.9));
          c.drawRect(ck.LTRBRect(a + 0.5, top + 0.5, e - 0.5, bottom - 0.5), p);
          p.setStyle(ck.PaintStyle.Fill);
        } else {
          p.setColor(hex(ck, C.line, 0.6));
          c.drawRect(ck.LTRBRect(a, top, e, bottom), p);
        }
      }
      c.restore();
    }
    // My range selection is drawn under the clips (drawLanes), as Live's light blue.
    // A Clip FX preview: the part it loops washed yellow on the clip, and a yellow line where it plays (the Preview button's color).
    const pv = scene.preview, pvr = pv && scene.rows[pv.row];
    if (pv && pvr) {
      const top = Math.max(RULER_H, rowTop(view, pvr)), bottom = Math.min(view.height, rowTop(view, pvr) + pvr.h);
      if (bottom > top) {
        p.setStyle(ck.PaintStyle.Fill);
        p.setColor(hex(ck, C.yellow, 0.14));
        c.drawRect(ck.LTRBRect(Math.max(0, this.x(view, pv.s)), top, Math.min(view.width, this.x(view, pv.e)), bottom), p);
        const x = Math.round(this.x(view, pv.tick)) + 0.5;
        if (x >= 0 && x <= view.width) {
          p.setColor(hex(ck, C.yellow));
          c.drawRect(ck.LTRBRect(x - 0.5, top, x + 0.5, bottom), p);
        }
      }
    }
    // My playhead.
    // On whole device pixels, not CSS pixels: on a Retina screen it moves in half steps, twice as smooth.
    const px = (Math.round((this.x(view, scene.playhead) - 0.5) * this.dpr) + 0.5 * this.dpr) / this.dpr;
    if (px >= 0 && px <= view.width) {
      p.setColor(hex(ck, C.white));
      const tri = this.poly([px - 5, MARKERS_H, px + 5, MARKERS_H, px, MARKERS_H + 7]);
      c.drawPath(tri, p);
      tri.delete();
      const last = scene.rows[scene.rows.length - 1];
      const bottom = Math.min(view.height, last ? rowTop(view, last) + last.h : RULER_H - view.scrollY);
      c.drawRect(ck.LTRBRect(px - 0.5, MARKERS_H, px + 0.5, Math.max(RULER_H, bottom)), p);
    }
    // Collaborators' cursors (PUX-41).
    for (const u of scene.cursors) {
      const x = this.x(view, u.tick), y = rowTop(view, u);
      if (x < 0 || x > view.width || y < RULER_H || y > view.height) continue;
      const arrow = this.poly([x, y, x + 12, y + 6.5, x + 6.5, y + 8, x + 4, y + 14]);
      p.setColor(hex(ck, u.color));
      c.drawPath(arrow, p);
      p.setStyle(ck.PaintStyle.Stroke);
      p.setStrokeWidth(1.2);
      p.setColor(hex(ck, C.white));
      c.drawPath(arrow, p);
      p.setStyle(ck.PaintStyle.Fill);
      arrow.delete();
      const tw = this.width(u.name, this.smallFont) + 14;
      p.setColor(hex(ck, u.color));
      c.drawRRect(ck.RRectXY(ck.XYWHRect(x + 10, y + 13, tw, 17), 2, 2), p);
      p.setColor(hex(ck, C.ink));
      this.text(c, u.name, x + 17, y + 25, Infinity, this.smallFont);
    }
  }

  /** Closed polygon from flat x,y pairs; caller deletes it. */
  private poly(xy: number[], closed = true): Path {
    const b = new this.ck.PathBuilder();
    b.moveTo(xy[0], xy[1]);
    for (let i = 2; i < xy.length; i += 2) b.lineTo(xy[i], xy[i + 1]);
    if (closed) b.close();
    return b.detachAndDelete();
  }

  // Text is drawn by the browser's own text engine (Canvas 2D), as the panels'
  // text is, and placed as images on whole device pixels: CanvasKit's own
  // glyphs (FreeType in Wasm) came out soft and heavy next to the headers on a
  // Mac (Leo 2026-10-29). Each text, size and color is made once.
  /** The panels' font (SF Pro on a Mac, else the bundled Inter) at a canvas font's size. */
  private css(font: Font) { return `500 ${font.size}px ${SANS}`; }
  private measure = document.createElement("canvas").getContext("2d")!;
  private labels = new Map<string, { img: Image; w: number; h: number; asc: number }>();
  private labelDpr = 0;
  /** Where each text is drawn before it is copied into an image (a resize clears it). */
  private scratch = document.createElement("canvas");
  // Text widths are measured once per font (names and labels repeat every frame).
  private widths = new Map<Font, Map<string, number>>();
  private width(text: string, font: Font): number {
    let m = this.widths.get(font);
    if (!m) this.widths.set(font, (m = new Map()));
    let w = m.get(text);
    if (w === undefined) {
      if (m.size > 5000) m.clear();
      this.measure.font = this.css(font);
      w = this.measure.measureText(text).width;
      m.set(text, w);
    }
    return w;
  }

  /** The panels' fonts have loaded: text made before then may be in a stand-in font, so it is made again. */
  fontsChanged() {
    for (const l of this.labels.values()) l.img.delete();
    this.labels.clear();
    this.widths.clear();
  }

  /** Text as an image in the paint's color, made by Canvas 2D at the canvas's pixel ratio; the least recently drawn go first. */
  private label(text: string, font: Font) {
    if (this.labelDpr !== this.dpr) { this.fontsChanged(); this.labelDpr = this.dpr; }
    const [r, g, b, a] = this.paint.getColor();
    const key = `${font.size} ${r.toFixed(3)},${g.toFixed(3)},${b.toFixed(3)},${a.toFixed(3)}|${text}`;
    let l = this.labels.get(key);
    if (l) { this.labels.delete(key); this.labels.set(key, l); return l; }
    if (this.labels.size > 3000) {
      for (const [k, old] of this.labels) { old.img.delete(); this.labels.delete(k); if (this.labels.size <= 2500) break; }
    }
    const d = this.dpr, size = font.size;
    const asc = Math.ceil(size * 1.05 * d), el = this.scratch;
    el.width = Math.max(1, Math.ceil((this.width(text, font) + 2) * d));
    el.height = asc + Math.ceil(size * 0.35 * d);
    const g2 = el.getContext("2d")!;
    g2.scale(d, d);
    g2.font = this.css(font);
    g2.fillStyle = `rgba(${Math.round(r * 255)},${Math.round(g * 255)},${Math.round(b * 255)},${a})`;
    g2.fillText(text, 0, asc / d);
    l = { img: this.ck.MakeImageFromCanvasImageSource(el), w: el.width, h: el.height, asc };
    this.labels.set(key, l);
    return l;
  }

  /** Draws text (its baseline at y) in the paint's color, cut to maxWidth with an ellipsis. */
  private text(c: Canvas, text: string, x: number, y: number, maxWidth: number, font: Font) {
    if (maxWidth < 8 || !text) return;
    let t = text;
    if (this.width(t, font) > maxWidth) {
      while (t.length > 1 && this.width(t + "…", font) > maxWidth) t = t.slice(0, -1);
      t += "…";
    }
    const ck = this.ck, p = this.paint, l = this.label(t, font), d = this.dpr;
    // On whole device pixels, so the image's pixels land 1:1 on the screen's.
    const px = Math.round(x * d) / d, py = Math.round(y * d) / d - l.asc / d;
    const color = p.getColor();
    p.setColor(ck.WHITE);
    c.drawImageRectOptions(l.img, ck.XYWHRect(0, 0, l.w, l.h), ck.XYWHRect(px, py, l.w / d, l.h / d), ck.FilterMode.Nearest, ck.MipmapMode.None, p);
    p.setColor(color);
  }
}
