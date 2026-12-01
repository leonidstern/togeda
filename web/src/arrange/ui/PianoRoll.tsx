// Piano roll (Leo 2026-11-28, "midi piano roll like in ableton", stage 1):
// a MIDI clip's notes in the Clip View, as Live's MIDI editor works, drawn in
// Togeda's own look. Keys down the left (click one to hear it), bars on the
// ruler, notes on the grid, velocity under it.
//
// - Double-click the grid: a note there, one grid step long (the last length
//   you gave one, as Live). Double-click a note: it goes.
// - Drag a note to move it (time on the grid, pitch by rows); its right edge
//   to change its length, its left edge to move its start. Option-drag copies.
// - Drag on the empty grid: box-select (Shift adds). Delete removes the
//   selection, Up/Down move it a semitone (Shift: an octave), Left/Right a
//   grid step, Cmd+A selects every note.
// - Velocity: drag a note's stem in the lane under the grid (all selected
//   notes move by as much).
// - The loop brace on the ruler (Loop on in the clip's settings): drag its
//   ends to set the loop, its middle to move it.
// Edits snap to the toolbar's grid (a sixteenth when it's Bar, Frame or Off);
// Cmd held puts them where you let go. Each gesture is one Undo step.
// Cmd+scroll or a pinch zooms, scroll moves through the pitches, Shift+scroll
// along the clip; Option+scroll, or a drag sideways on the keys, makes the rows taller or shorter (Leo
// 2026-11-29, pick 71, Live's); a drag down or up on the ruler zooms around the pointer, sideways scrolls
// (pick 73). A click on a key selects that pitch's notes, a drag down the keys a range (pick 76). The lanes
// under the grid (pick 74) are switched on the bar above them, at most two, and the bar's free part sizes them.
// Notes are in the clip's source ticks (model.ts Clip.notes);
// the view and the snap are in the timeline's ticks.

import { useEffect, useRef, useState } from "react";
import { ToggleButton } from "react-aria-components";
import { dark } from "../canvas";
import { C } from "../../palette";
import { dragEnded, dragStarted } from "../drags";
import { PPQ, notesIn, type Clip, type Note } from "../model";
import { info } from "../info";
import { isMac } from "../keys";
import { rulerMarks } from "../rulerMarks";
import { fmtBars } from "../values";
import { useApp, type RollLane } from "./ctx";
import { keepRollPrefs, LANE_MAX, LANE_MIN } from "../rollPrefs";
import { useSignal } from "../../ui/store";
import { drumName, inScale, scaleStep, snapToScale } from "../midiTools";
import { CC_NAMED, ccAt, ccName, ccShort, ccShown, thinCc, type CcPt } from "../ccLanes";

const RULER = 24;
const KEYS = 44;
/** The bar over the lanes: their buttons, and its free part sizes them (pick 74). */
const BAR = 20;
const EDGE = 5; // px of a note's ends that change its length
const font = "10px -apple-system, BlinkMacSystemFont, 'SF Pro Text', Inter, sans-serif";
const NAMES = ["C", "C♯", "D", "D♯", "E", "F", "F♯", "G", "G♯", "A", "A♯", "B"];
const BLACK = new Set([1, 3, 6, 8, 10]);
/** C3 is middle C (60), as in Live and Logic. */
export const noteName = (p: number) => `${NAMES[p % 12]}${Math.floor(p / 12) - 2}`;
const clamp = (v: number, a: number, b: number) => Math.max(a, Math.min(b, v));

// A short tone for the keys and new notes, as the engine's test tone sounds (no instruments yet).
let audition: AudioContext | null = null;
export function hearNote(p: number, v = 100) {
  try {
    audition ??= new AudioContext();
    const t = audition.currentTime, o = audition.createOscillator(), g = audition.createGain();
    o.frequency.value = 440 * Math.pow(2, (p - 69) / 12);
    g.gain.setValueAtTime(0, t);
    g.gain.linearRampToValueAtTime(0.3 * (v / 127), t + 0.003);
    g.gain.setValueAtTime(0.3 * (v / 127), t + 0.25);
    g.gain.linearRampToValueAtTime(0, t + 0.3);
    o.connect(g).connect(audition.destination);
    o.start(t); o.stop(t + 0.32);
  } catch { /* no audio here: the note is still written */ }
}

type Grab =
  | { kind: "move" | "len" | "start"; id: string; x0: number; y0: number; t0: number; p0: number; copy: boolean; moved: boolean }
  | { kind: "box"; x0: number; y0: number; x1: number; y1: number; add: boolean; moved: boolean }
  | { kind: "vel"; id: string; y0: number; v0: number; moved: boolean; what: "v" | "c" | "r"; span: number }
  | { kind: "paint"; p: number; moved: boolean; made: Map<number, Note> }
  | { kind: "stretch"; end: "s" | "e"; a: number; b: number; x0: number; moved: boolean }
  | { kind: "velpaint"; lastX: number; moved: boolean; what: "v" | "c"; lane: Lane }
  | { kind: "loop-s" | "loop-e" | "loop-move"; x0: number; l0: [number, number]; moved: boolean }
  | { kind: "ruler"; x0: number; y0: number; v0: number; v1: number; moved: boolean }
  // The keys (picks 71 and 76): a click selects a pitch's notes, a drag down them a range, a drag sideways the row height.
  | { kind: "keys"; x0: number; y0: number; p0: number; row0: number; idx0: number; was: string[]; add: boolean; mode: "" | "zoom" | "select" }
  // A controller lane (pick 2): a stroke drawn (or one click: a point), or a point dragged.
  | { kind: "ccdraw"; lane: string; rect: Lane; stroke: CcPt[]; lastX: number; moved: boolean }
  | { kind: "ccpt"; lane: string; rect: Lane; i: number; x0: number; y0: number; moved: boolean };

/** A lane under the grid, where it is. */
type Lane = { id: RollLane; y: number; hgt: number };
/** A lane's name on its button and in the keys column. */
const laneName = (l: RollLane) => (l === "vel" ? "Velocity" : l === "chance" ? "Chance" : ccName(l.slice(3)));
const laneShort = (l: RollLane) => (l === "vel" ? "Vel" : l === "chance" ? "Chance" : ccShort(l.slice(3)));
/** The lanes the bar names; any other controller lane shows on More. */
const BAR_LANES: RollLane[] = ["vel", "chance", "cc:pb", "cc:1"];

/**
 * `others`: more selected MIDI clips (Live's Multi-Clip Editing, pick 14): their notes show in their tracks'
 * colors behind this clip's, read-only; a click on one, or on its name over the ruler, focuses it (`onFocus`).
 */
export function PianoRoll({ clip, color, others = [], onFocus }: { clip: Clip; color: string; others?: Clip[]; onFocus?: (clip: string) => void }) {
  const app = useApp();
  const { model, canEdit, undo } = app;
  const box = useRef<HTMLDivElement>(null);
  /** The roll's height this render used for the lanes; the draw loop renders again when the box differs. */
  const renderH = useRef(0);
  const cv = useRef<HTMLCanvasElement>(null);
  const grab = useRef<Grab | null>(null);
  // Notes as they are mid-drag (by id; copies under new keys), and the loop mid-drag.
  const [draft, setDraft] = useState<{ notes?: Map<string, Note>; loop?: [number, number]; cc?: { lane: string; pts: CcPt[] } }>({});
  useSignal(app.ui);
  // The selected notes live in the page's state, so the clip's settings (Transform) act on them too.
  const selIds = app.st.noteSel.clip === clip.id ? new Set(app.st.noteSel.ids) : new Set<string>();
  const [, redraw] = useState(0);
  const select = (ids: Iterable<string>) => { app.st.noteSel = { clip: clip.id, ids: [...ids] }; app.ui.bump(); redraw((n) => n + 1); };
  const [zoom, setZoom] = useState<{ clip: string; v0: number; v1: number } | null>(null);
  const lastLen = useRef(0);
  const zoomBack = useRef<({ clip: string; v0: number; v1: number } | null)[]>([]);
  useEffect(() => { if (!grab.current) setDraft({}); }, [clip]);

  const fpt = model.midiFramesPerTick();
  const o = clip.span.o / fpt, len = clip.span.n / fpt;
  /** Timeline tick of a source tick, and back. */
  const shift = clip.span.s - o;
  const s = clip.span.s, e = s + len;
  // Before on an agent's edit (ui/Collab.tsx) shows its notes from before, read-only.
  const before = app.st.notesOver?.map.get(clip.id);
  const trying = !!before;
  const base = before ?? clip.notes ?? [];
  const notes: Note[] = draft.notes
    ? [...base.filter((n) => !draft.notes!.has(n.id)), ...draft.notes.values()]
    : base;
  const loop = draft.loop ?? clip.ml ?? null;
  // The lanes under the roll (pick 74), their height, and the row height (pick 71).
  const ROW = app.st.rollRow, shownLanes = app.st.rollLanes;
  /** The tallest a lane can be with this many lanes: the grid keeps eight rows. */
  renderH.current = box.current?.clientHeight ?? 300;
  const laneMax = (n: number) => Math.max(LANE_MIN, Math.floor((renderH.current - RULER - BAR - 8 * ROW - (Math.max(1, n) - 1)) / Math.max(1, n)));
  // The kept height is what the person asked for; a second lane or a shorter view shows less of it.
  const LH = Math.min(app.st.rollLaneH, laneMax(shownLanes.length));
  const lanesH = shownLanes.length ? shownLanes.length * LH + shownLanes.length - 1 : 0;
  /** A controller lane's points (pick 2), as they are mid-drag. */
  const ptsOf = (cc: string): CcPt[] => (draft.cc?.lane === cc ? draft.cc.pts : clip.cc?.[cc] ?? []);
  const ccOf = (l: RollLane) => (l.startsWith("cc:") ? l.slice(3) : null);
  const keepPrefs = () => { keepRollPrefs(app.st); app.ui.bump(); redraw((k) => k + 1); };
  const setLanes = (next: RollLane[]) => { app.st.rollLanes = next; keepPrefs(); };
  /** A lane's button: on shows it (a third replaces the second), off hides it. */
  const toggleLane = (l: RollLane) => {
    const cur = app.st.rollLanes;
    setLanes(cur.includes(l) ? cur.filter((x) => x !== l) : cur.length < 2 ? [...cur, l] : [cur[0], l]);
  };

  // Pitches shown: the clip's notes in the middle at first (C3 up an octave for an empty clip).
  const [top, setTop] = useState<{ clip: string; p: number } | null>(null);
  // The other clips' notes, as they sit on the timeline (ticks) and in pitch.
  const otherNotes = others.flatMap((oc) => {
    const ofs = oc.span.s - oc.span.o / fpt, ol = oc.span.o / fpt, oe = ol + oc.span.n / fpt;
    return notesIn(oc, ol, oe).filter((n) => !n.off).map((n) => ({ clip: oc.id, track: oc.span.t, p: n.p, s: n.t + ofs, e: Math.min(n.t + n.d, oe) + ofs }));
  });
  const pitches = [...base.map((n) => n.p), ...otherNotes.map((n) => n.p)];
  const span0 = pitches.length ? [Math.min(...pitches), Math.max(...pitches)] : [60, 72];
  const rows = () => Math.max(1, Math.floor(((box.current?.clientHeight ?? 200) - RULER - BAR - lanesH) / ROW));
  // The rows, top to bottom (Fold, pick 31): every pitch, the pitches with notes, or the scale's.
  const scale = model.scale();
  const fold = app.st.rollFold;
  /** A pitch in the project's scale unless `free` (Snap to Key, pick 66). */
  const keyed = (p: number, free: boolean) => (scale && !free && !drums ? snapToScale(scale, p) : p);
  // A drum track (pick 57): rows and notes named as drums (kick, snare, hat…).
  const drums = model.track(clip.span.t)?.role === "drums";
  const label = (p: number) => (drums ? drumName(p) ?? noteName(p) : noteName(p));
  const all = Array.from({ length: 128 }, (_, i) => 127 - i);
  const list = fold === "notes" && pitches.length ? [...new Set(pitches)].sort((a, b) => b - a)
    : fold === "scale" && scale ? all.filter((p) => inScale(scale, p)) : all;
  const indexOf = new Map(list.map((p, i) => [p, i]));
  const topP0 = top && top.clip === clip.id ? top.p : clamp(Math.round((span0[0] + span0[1]) / 2 + rows() / 2), rows() - 1, 127);
  // The row at the top: the first one at or under topP, kept so the view is full.
  const topIdx = clamp(list.findIndex((p) => p <= topP0) < 0 ? list.length - 1 : list.findIndex((p) => p <= topP0), 0, Math.max(0, list.length - rows()));
  const topP = list[topIdx] ?? topP0;
  // Kept once shown, so adding or moving notes never scrolls the keys under the pointer.
  useEffect(() => { if (!top || top.clip !== clip.id) setTop({ clip: clip.id, p: topP }); });

  // The view: the clip with a beat on either side, or where it was zoomed to.
  const allS = Math.min(s, ...others.map((c) => c.span.s)), allE = Math.max(e, ...others.map((c) => model.clipEnd(c)));
  const f0 = Math.max(0, allS - PPQ), f1 = allE + PPQ;
  const zoomed = zoom && zoom.clip === clip.id ? zoom : null;
  const v0 = zoomed?.v0 ?? f0, v1 = zoomed?.v1 ?? f1;
  // Zoomed in while playing: the view turns the page when the playhead runs off its right edge (or jumps before
  // it), as the arrangement's Follow Playback does (Leo 2026-11-28, "follow playhead").
  useEffect(() => {
    if (!zoomed) return;
    let raf = 0, last = app.playhead();
    const loop = () => {
      const ph = app.playhead(), w = zoomed.v1 - zoomed.v0;
      if (ph !== last && ph >= s && ph < e && (ph > zoomed.v1 || ph < zoomed.v0)) {
        const v0n = Math.max(0, ph - w * 0.05);
        setZoom({ clip: clip.id, v0: v0n, v1: v0n + w });
        return;
      }
      last = ph;
      raf = requestAnimationFrame(loop);
    };
    raf = requestAnimationFrame(loop);
    return () => cancelAnimationFrame(raf);
  }, [zoomed?.v0, zoomed?.v1, clip.id, s, e]);
  const view = (a: number, b: number) => {
    const l = clamp(b - a, PPQ / 4, Math.max(PPQ, (f1 - f0) * 4));
    const st = clamp(a + (b - a - l) / 2, 0, Math.max(0, f1 + (f1 - f0) * 3 - l));
    setZoom({ clip: clip.id, v0: st, v1: st + l });
  };

  const geom = () => {
    const w = box.current?.clientWidth ?? 1, h = box.current?.clientHeight ?? 1;
    const gw = Math.max(1, w - KEYS);
    const x = (t: number) => KEYS + ((t - v0) / (v1 - v0)) * gw;
    const tick = (px: number) => v0 + ((px - KEYS) / gw) * (v1 - v0);
    const gridBottom = h - lanesH - BAR;
    const y = (p: number) => { const i = indexOf.get(p); return i === undefined ? -1e4 : RULER + (i - topIdx) * ROW; };
    const pitch = (py: number) => list[clamp(topIdx + Math.floor((py - RULER) / ROW), 0, list.length - 1)];
    const lanes: Lane[] = shownLanes.map((id, i) => ({ id, y: gridBottom + BAR + i * (LH + 1), hgt: LH }));
    return { w, h, x, tick, y, pitch, gridBottom, lanes };
  };

  /** The grid step in ticks: the toolbar's note value, a sixteenth for Bar, Frame or Off. */
  const step = () => {
    const sn = app.st.snap;
    if (/^\d+t$/.test(sn)) return ((PPQ * 4) / Number(sn.slice(0, -1))) * (2 / 3);
    if (/^\d+$/.test(sn)) return (PPQ * 4) / Number(sn);
    return PPQ / 4;
  };
  const free = (ev: { metaKey: boolean; ctrlKey: boolean }) => (isMac ? ev.metaKey : ev.ctrlKey);
  /** A timeline tick on the grid (counted from the bar lines), unless free. */
  const snapT = (t: number, off: boolean) => {
    if (off) return Math.round(t);
    const g = step(), bar = model.ticksPerBar();
    const b0 = Math.floor(t / bar) * bar;
    return b0 + Math.round((t - b0) / g) * g;
  };

  // ---------- Writing ----------
  const editable = canEdit() && !trying;
  const write = (name: string, put: Note[], remove: string[] = []) => {
    if (!editable) return [] as string[];
    let ids: string[] = [];
    undo.step(name, () => { ids = model.editNotes(clip.id, { put, remove }) ?? []; });
    return ids;
  };
  const addNote = (px: number, py: number, off: boolean) => {
    const { tick, pitch } = geom();
    // Snap to Key (pick 66, Bitwig 6): with a scale, a new note lands in it; Cmd puts it anywhere.
    const p = keyed(clamp(pitch(py), 0, 127), off);
    const t = snapT(tick(px), off);
    const d = lastLen.current || step();
    const ids = write("Add Note", [{ p, t: Math.max(0, t - shift), d, v: 100 } as Note]);
    if (ids.length) select(ids);
    hearNote(p);
  };

  /** Draw mode: a note in the grid cell under px on pitch p, one per cell, a grid step long. */
  const paintAt = (px: number, made: Map<number, Note>, p: number) => {
    const g = step(), t = geom().tick(px), bar = model.ticksPerBar(), b0 = Math.floor(t / bar) * bar;
    const cell = b0 + Math.floor((t - b0) / g) * g;
    if (made.has(cell) || cell < 0) return;
    made.set(cell, { id: `paint:${cell}`, p, t: Math.max(0, cell - shift), d: g, v: 100 });
    setDraft({ notes: new Map([...made.values()].map((n) => [n.id, n])) });
  };

  /** The selected notes' span (source ticks), with two or more selected (Note Stretch, pick 42): as they are mid-drag, so the markers move with a stretch. */
  const selSpan = (): [number, number] | null => {
    const sel = notes.filter((n) => selIds.has(n.id));
    return sel.length > 1 ? [Math.min(...sel.map((n) => n.t)), Math.max(...sel.map((n) => n.t + n.d))] : null;
  };
  const stretchAt = (px: number): "s" | "e" | null => {
    const sp = selSpan();
    if (!sp) return null;
    const { x } = geom();
    return Math.abs(px - x(sp[0] + shift)) < 6 ? "s" : Math.abs(px - x(sp[1] + shift)) < 6 ? "e" : null;
  };

  // ---------- Hit tests ----------
  const noteAt = (px: number, py: number): { n: Note; part: "move" | "len" | "start" } | null => {
    const { x, y } = geom();
    if (py < RULER || py >= geom().gridBottom || px < KEYS) return null;
    for (let i = notes.length - 1; i >= 0; i--) {
      const n = notes[i], nx0 = x(n.t + shift), nx1 = x(n.t + n.d + shift), ny = y(n.p);
      if (py < ny || py >= ny + ROW || px < nx0 - 1 || px > nx1 + 1) continue;
      const wide = nx1 - nx0 > EDGE * 3;
      return { n, part: wide && px > nx1 - EDGE ? "len" : wide && px < nx0 + EDGE ? "start" : "move" };
    }
    return null;
  };
  const velAt = (px: number): Note | null => {
    const { x } = geom();
    let best: Note | null = null, d = 5;
    for (const n of notes) { const k = Math.abs(x(n.t + shift) - px); if (k < d) { d = k; best = n; } }
    return best;
  };
  const loopPart = (px: number): "loop-s" | "loop-e" | "loop-move" | null => {
    if (!loop) return null;
    const { x } = geom(), a = x(loop[0] + shift), b = x(loop[0] + loop[1] + shift);
    if (Math.abs(px - a) < 5) return "loop-s";
    if (Math.abs(px - b) < 5) return "loop-e";
    return px > a && px < b ? "loop-move" : null;
  };

  /** The lane under py, if any. */
  const laneAt = (py: number) => geom().lanes.find((l) => py >= l.y && py < l.y + l.hgt) ?? null;
  /** A value 0..1 at py in a lane, and the lane's y of a value. */
  const laneVal = (l: Lane, py: number) => clamp((l.y + l.hgt - 4 - py) / (l.hgt - 10), 0, 1);
  const laneY = (l: Lane, v: number) => l.y + l.hgt - 4 - (l.hgt - 10) * v;

  // ---------- Drawing ----------
  function draw() {
    const el = cv.current, b = box.current;
    if (!el || !b) return;
    const { w, h, x, y, gridBottom } = geom();
    const dpr = devicePixelRatio || 1;
    if (el.width !== Math.round(w * dpr) || el.height !== Math.round(h * dpr)) {
      el.width = Math.round(w * dpr); el.height = Math.round(h * dpr);
      el.style.width = `${w}px`; el.style.height = `${h}px`;
    }
    const g = el.getContext("2d")!;
    g.setTransform(dpr, 0, 0, dpr, 0, 0);
    g.clearRect(0, 0, w, h);
    g.font = font;
    g.textBaseline = "middle";
    // Rows: black keys' rows a step darker, C rows with a line above.
    g.fillStyle = C.track;
    g.fillRect(KEYS, RULER, w - KEYS, gridBottom - RULER);
    const shown = list.slice(topIdx, topIdx + rows() + 1);
    for (const p of shown) {
      const ry = y(p);
      if (ry >= gridBottom) break;
      // With a scale (pick 26) the rows outside it are darker and the root's row has a line; else the black keys are darker.
      if (scale ? !inScale(scale, p) : BLACK.has(p % 12)) { g.fillStyle = C.lane; g.fillRect(KEYS, ry, w - KEYS, ROW); }
      if (scale ? (p - scale.root) % 12 === 0 : p % 12 === 0) { g.fillStyle = C.panel; g.fillRect(KEYS, ry + ROW - 1, w - KEYS, 1); }
    }
    // The clip's part of its source: outside it the grid is dimmed (Live's clip region).
    // Bars, beats and grid steps.
    const sigs = model.tempoMap().sigStarts().map((sg) => ({ bar: sg.bar, tick: sg.tick, tpb: (PPQ * 4 * sg.n) / sg.d, beat: (PPQ * 4) / sg.d }));
    const gstep = step(), px = (w - KEYS) / (v1 - v0);
    if (gstep * px >= 6) {
      for (let t = Math.ceil(v0 / gstep) * gstep; t <= v1; t += gstep) {
        g.fillStyle = C.beat; g.fillRect(Math.round(x(t)), RULER, 1, gridBottom - RULER);
      }
    }
    const { marks } = rulerMarks(sigs, v0, v1, px, (t) => g.measureText(t).width);
    g.fillStyle = C.panel;
    g.fillRect(KEYS, 0, w - KEYS, RULER);
    for (const m of marks) {
      const bx = Math.round(x(m.t)) + 0.5;
      if (bx < KEYS) continue;
      if (!m.sub) { g.fillStyle = C.bar; g.fillRect(bx, RULER, 1, gridBottom - RULER); g.fillStyle = C.sel; g.fillRect(bx, RULER, 1, gridBottom - RULER); }
      g.fillStyle = C.ctl;
      g.fillRect(bx, m.sub ? RULER / 2 : 0, 1, m.sub ? RULER / 2 : RULER);
      g.fillStyle = C.text2;
      g.fillText(m.text, bx + 4, RULER / 2);
    }
    // Outside the clip: dimmed.
    g.fillStyle = "rgba(0,0,0,0.35)";
    const xs = Math.max(KEYS, x(s)), xe = Math.min(w, x(e));
    if (xs > KEYS) g.fillRect(KEYS, RULER, xs - KEYS, h - RULER);
    if (xe < w) g.fillRect(xe, RULER, w - xe, h - RULER);
    g.fillStyle = C.line;
    g.fillRect(0, RULER - 1, w, 1);
    // The loop brace (Live's), on the ruler.
    if (loop) {
      const a = x(loop[0] + shift), bb = x(loop[0] + loop[1] + shift);
      g.fillStyle = C.ctl;
      g.fillRect(a, 2, bb - a, 6);
      g.fillStyle = C.text;
      g.fillRect(a, 2, 2, RULER - 4); g.fillRect(bb - 2, 2, 2, RULER - 4);
    }
    // Note Stretch markers over the selection's ends (pick 42).
    const sp = selSpan();
    if (sp && editable) {
      g.fillStyle = C.accent;
      for (const t of sp) { const mx = Math.round(x(t + shift)); g.beginPath(); g.moveTo(mx - 5, RULER - 9); g.lineTo(mx + 5, RULER - 9); g.lineTo(mx, RULER - 2); g.fill(); }
    }
    // Repeats of the loop past its end: faint, not editable.
    const ink = dark(color) ? C.white : C.ink;
    if (loop) {
      const ghosts = notesIn({ notes, ml: loop }, o, o + len).filter((n) => n.t >= loop[0] + loop[1] || n.t < loop[0]);
      g.globalAlpha = 0.35;
      g.fillStyle = color;
      for (const n of ghosts) {
        const nx0 = x(n.t + shift), nx1 = x(n.t + n.d + shift), ny = y(n.p);
        if (ny < RULER || ny >= gridBottom || nx1 < KEYS || nx0 > w) continue;
        g.fillRect(Math.max(KEYS, nx0), ny + 1, Math.max(2, nx1 - Math.max(KEYS, nx0) - 1), ROW - 2);
      }
      g.globalAlpha = 1;
    }
    // Notes: the track's color, selected ones blue (the accent means selected).
    g.save();
    g.beginPath(); g.rect(KEYS, RULER, w - KEYS, gridBottom - RULER); g.clip();
    // The other selected clips' notes, in their tracks' colors, faint and behind (pick 14).
    for (const n of otherNotes) {
      const nx0 = x(n.s), nx1 = x(n.e), ny = y(n.p);
      if (ny + ROW < RULER || ny >= gridBottom || nx1 < KEYS || nx0 > w) continue;
      const t = model.track(n.track);
      g.globalAlpha = 0.4;
      g.fillStyle = t ? app.trackColor(t) : C.sel;
      g.beginPath(); g.roundRect(nx0 + 0.5, ny + 2, Math.max(2, nx1 - nx0 - 1), ROW - 4, 1); g.fill();
    }
    g.globalAlpha = 1;
    for (const n of notes) {
      const nx0 = x(n.t + shift), nx1 = x(n.t + n.d + shift), ny = y(n.p);
      if (ny + ROW < RULER || ny >= gridBottom || nx1 < KEYS || nx0 > w) continue;
      const on = selIds.has(n.id);
      const outside = n.t + n.d <= o || n.t >= o + len;
      g.globalAlpha = (outside ? 0.45 : 0.55 + 0.45 * (n.v / 127)) * (n.c !== undefined ? 0.45 + 0.55 * n.c : 1);
      g.fillStyle = on ? C.accent : n.off ? C.sel : color; // deactivated (pick 40): grey
      if (n.off) g.globalAlpha = 0.6;
      g.beginPath(); g.roundRect(nx0 + 0.5, ny + 1, Math.max(2, nx1 - nx0 - 1), ROW - 2, 1); g.fill();
      g.globalAlpha = 1;
      // Repeats (pick 63): a tick where each hit starts; plays on some passes only (pick 64): a dashed top edge.
      if (n.op?.rp) {
        const k = n.op.rp, ex = Math.pow(2, -(n.op.rc ?? 0));
        g.fillStyle = on ? C.white : ink;
        for (let i = 1; i < k; i++) g.fillRect(Math.round(nx0 + (nx1 - nx0) * Math.pow(i / k, ex)), ny + 2, 1, ROW - 4);
      }
      if (n.op?.oc || n.op?.rec) {
        g.fillStyle = on ? C.white : ink;
        for (let xx = nx0 + 2; xx < nx1 - 2; xx += 4) g.fillRect(xx, ny + 1, 2, 1);
      }
      // Locked for agents (pick 15): a 1 px frame, so it reads as held.
      if (n.lk) { g.strokeStyle = on ? C.white : C.text; g.lineWidth = 1; g.strokeRect(nx0 + 1, ny + 1.5, Math.max(1, nx1 - nx0 - 2), ROW - 3); }
      if (nx1 - nx0 > 34) { g.fillStyle = on ? C.white : ink; g.fillText(label(n.p), nx0 + 4, ny + ROW / 2 + 0.5); }
    }
    g.restore();
    // A box being dragged.
    const gb = grab.current;
    if (gb?.kind === "box" && gb.moved) {
      g.fillStyle = "rgba(10,132,255,0.14)";
      g.fillRect(Math.min(gb.x0, gb.x1), Math.min(gb.y0, gb.y1), Math.abs(gb.x1 - gb.x0), Math.abs(gb.y1 - gb.y0));
      g.fillStyle = C.accent;
      g.strokeStyle = C.accent; g.lineWidth = 1;
      g.strokeRect(Math.min(gb.x0, gb.x1) + 0.5, Math.min(gb.y0, gb.y1) + 0.5, Math.abs(gb.x1 - gb.x0), Math.abs(gb.y1 - gb.y0));
    }
    // The bar over the lanes (its buttons are the page's, over it), then each lane (pick 74).
    g.fillStyle = C.panel;
    g.fillRect(0, gridBottom, w, BAR);
    g.fillStyle = C.line;
    g.fillRect(0, gridBottom, w, 1);
    const lanesNow = geom().lanes;
    for (const L of lanesNow) {
      g.fillStyle = C.lane;
      g.fillRect(KEYS, L.y, w - KEYS, L.hgt);
      g.fillStyle = C.line;
      g.fillRect(0, L.y - 1, w, 1);
      const cc = ccOf(L.id);
      if (cc) {
        // A controller lane: its line in the track's color, flat before the first point and after the last, the
        // points as small squares; pitch bend's middle (and Pan's) as a line.
        const pts = ptsOf(cc), vy = (v: number) => laneY(L, v);
        if (cc === "pb" || cc === "10") { g.fillStyle = C.line; g.fillRect(KEYS, Math.round(vy(0.5)), w - KEYS, 1); }
        if (pts.length) {
          g.save();
          g.beginPath(); g.rect(KEYS, L.y, w - KEYS, L.hgt); g.clip();
          g.strokeStyle = color; g.lineWidth = 1.5;
          g.beginPath();
          g.moveTo(KEYS, vy(pts[0][1]));
          for (const [t, v] of pts) g.lineTo(x(t + shift), vy(v));
          g.lineTo(w, vy(pts[pts.length - 1][1]));
          g.stroke();
          for (const [t, v] of pts) { const px = x(t + shift); if (px >= KEYS - 3 && px <= w + 3) { g.fillStyle = C.white; g.fillRect(Math.round(px) - 2, Math.round(vy(v)) - 2, 4, 4); } }
          g.restore();
        }
        continue;
      }
      // Velocity and its range (a paler part down from it, pick 27), or Chance.
      const span = L.hgt - 10;
      for (const n of notes) {
        const nx = x(n.t + shift);
        if (nx < KEYS || nx > w) continue;
        const val = L.id === "chance" ? n.c ?? 1 : n.v / 127;
        const hh = span * val, vy = L.y + L.hgt - 4 - hh;
        g.fillStyle = selIds.has(n.id) ? C.accent : color;
        if (L.id === "vel" && n.r) {
          g.globalAlpha = 0.35;
          g.fillRect(Math.round(nx) - 2, vy, 6, Math.min(hh, (span * n.r) / 127));
          g.globalAlpha = 1;
        }
        g.fillRect(Math.round(nx), vy, 2, hh);
        g.fillRect(Math.round(nx) - 2, vy, 6, 2);
      }
    }
    // Keys: white keys full width, black keys shorter, C named on its key (C3 is middle C).
    g.fillStyle = C.panel;
    g.fillRect(0, 0, KEYS, h);
    g.save();
    g.beginPath(); g.rect(0, RULER, KEYS, gridBottom - RULER); g.clip();
    if (fold !== "off" || drums) {
      // Folded: one key per row, each named (Live's Fold).
      for (const p of shown) {
        const ry = y(p);
        g.fillStyle = BLACK.has(p % 12) ? C.ink : C.text2;
        g.fillRect(0, ry, KEYS - 1, ROW - 1);
        g.fillStyle = BLACK.has(p % 12) ? C.text2 : C.ink;
        g.fillText(label(p), 4, ry + ROW / 2 + 0.5);
      }
    } else {
      for (const p of shown) {
        const ry = y(p);
        if (BLACK.has(p % 12)) continue;
        g.fillStyle = C.text2;
        g.fillRect(0, ry, KEYS - 1, ROW);
        // A line between white keys that meet with no black key between (B-C, E-F).
        if (p % 12 === 0 || p % 12 === 5) { g.fillStyle = C.sel; g.fillRect(0, ry + ROW - 1, KEYS - 1, 1); }
        // C is named; with rows 14 px or taller, every white key (pick 71).
        if (p % 12 === 0 || ROW >= 14) { g.fillStyle = C.ink; g.fillText(noteName(p), KEYS - 4 - g.measureText(noteName(p)).width, ry + ROW / 2 + 0.5); }
      }
      for (const p of shown) {
        if (!BLACK.has(p % 12)) continue;
        g.fillStyle = C.ink;
        g.fillRect(0, y(p), Math.round(KEYS * 0.58), ROW);
      }
    }
    // The notes a key selected (pick 76): their key lit.
    const lit = new Set(notes.filter((n) => selIds.has(n.id)).map((n) => n.p));
    if (lit.size) {
      g.globalAlpha = 0.35; g.fillStyle = C.accent;
      for (const p of shown) if (lit.has(p)) g.fillRect(0, y(p), KEYS - 1, ROW);
      g.globalAlpha = 1;
    }
    g.restore();
    g.fillStyle = C.panel; g.fillRect(0, 0, KEYS, RULER);
    // Each lane's name: a click picks what the lane shows.
    for (const L of lanesNow) {
      g.fillStyle = C.panel; g.fillRect(0, L.y, KEYS - 1, L.hgt);
      g.fillStyle = C.text2;
      g.fillText(laneShort(L.id), 6, L.y + L.hgt / 2 - (L.hgt >= 30 ? 5 : 0));
      if (L.hgt >= 30) g.fillText("▾", 6, L.y + L.hgt / 2 + 7);
    }
    g.fillStyle = C.line; g.fillRect(KEYS - 1, 0, 1, h);
    // The playhead.
    const ph = app.playhead();
    if (ph >= v0 && ph <= v1) { g.fillStyle = C.white; g.fillRect(Math.round(x(ph) * dpr) / dpr, RULER, 1, h - RULER); } // on device pixels: it glides
  }
  useEffect(() => { draw(); });
  useEffect(() => {
    let raf = 0, last = "";
    const loopFn = () => {
      const key = `${app.playhead()}|${box.current?.clientWidth}x${box.current?.clientHeight}`;
      // A new height renders again, so the lanes fit what's left (laneMax) before drawing.
      if (box.current && box.current.clientHeight !== renderH.current) redraw((k) => k + 1);
      else if (key !== last) { last = key; draw(); }
      raf = requestAnimationFrame(loopFn);
    };
    raf = requestAnimationFrame(loopFn);
    return () => cancelAnimationFrame(raf);
  });

  /** The rows `row` px tall (6 to 24), keeping the pitch at py where it is (pick 71). */
  const rowZoom = (row: number, py: number) => {
    const next = clamp(Math.round(row), 6, 24);
    if (next === ROW) return;
    const i = clamp(topIdx + Math.floor((py - RULER) / ROW), 0, list.length - 1), k = Math.floor((py - RULER) / next);
    app.st.rollRow = next;
    setTop({ clip: clip.id, p: list[clamp(i - k, 0, list.length - 1)] });
    keepPrefs();
    info.drag(`Rows ${next} px`);
  };

  // ---------- Wheel ----------
  const wheel = useRef<(ev: WheelEvent) => void>(() => {});
  wheel.current = (ev) => {
    ev.preventDefault();
    const r = box.current!.getBoundingClientRect(), px = ev.clientX - r.left;
    const d = (ev.deltaY || ev.deltaX) * (ev.deltaMode === 1 ? 33 : 1);
    if (ev.altKey && !ev.ctrlKey && !ev.metaKey) {
      // Option+scroll: taller or shorter rows, the pitch under the pointer kept where it is (pick 71).
      rowZoom(ROW + (d < 0 ? 1 : -1), ev.clientY - r.top);
      return;
    }
    if (ev.ctrlKey || ev.metaKey) {
      const k = Math.exp(-clamp(d, -25, 25) * 0.01), { tick } = geom(), at = tick(px), l = (v1 - v0) / k;
      const f = (px - KEYS) / Math.max(1, r.width - KEYS);
      view(at - f * l, at - f * l + l);
      return;
    }
    if (ev.shiftKey || Math.abs(ev.deltaX) > Math.abs(ev.deltaY)) {
      const by = ((ev.shiftKey ? ev.deltaY : ev.deltaX) / r.width) * (v1 - v0);
      view(v0 + by, v1 + by);
      return;
    }
    const by = Math.round(-ev.deltaY / 12) || -Math.sign(ev.deltaY);
    setTop({ clip: clip.id, p: list[clamp(topIdx - by, 0, Math.max(0, list.length - rows()))] ?? topP });
  };
  useEffect(() => {
    const el = cv.current;
    if (!el) return;
    const on = (ev: WheelEvent) => wheel.current(ev);
    el.addEventListener("wheel", on, { passive: false });
    return () => el.removeEventListener("wheel", on);
  }, []);

  // ---------- Controller lanes (pick 2) ----------
  /** A stroke over a lane: what was there outside the stroke's ticks, and the stroke. */
  const mergeStroke = (pts: CcPt[], stroke: CcPt[], thin = false): CcPt[] => {
    const lo = Math.min(...stroke.map((p) => p[0])), hi = Math.max(...stroke.map((p) => p[0]));
    const drawn = thin ? thinCc(stroke) : [...stroke].sort((a, b) => a[0] - b[0]);
    return [...pts.filter(([t]) => t < lo || t > hi), ...drawn].sort((a, b) => a[0] - b[0]);
  };
  const writeCc = (name: string, lane: string, pts: CcPt[] | null) => {
    setDraft({});
    if (!editable) return;
    undo.step(name, () => model.setClipCC(clip.id, lane, pts && pts.length ? pts : null));
  };
  /**
   * What a lane shows: from its name (`at` its place, replacing it) or from the bar's More (`at` "more": shown or
   * hidden, as the bar's buttons). Velocity, Chance, and the controller lanes (pick 2).
   */
  function laneMenu(cx: number, cy: number, at: number | "more") {
    const shownNow = app.st.rollLanes;
    const pick = (l: RollLane) => {
      if (at === "more") { toggleLane(l); return; }
      const next = [...shownNow];
      const other = next.indexOf(l);
      if (other >= 0 && other !== at) next.splice(other, 1); // one lane each
      next[Math.min(at, next.length)] = l;
      setLanes(next.filter((x, i) => next.indexOf(x) === i).slice(0, 2));
    };
    const is = (l: RollLane) => (at === "more" ? shownNow.includes(l) : shownNow[at] === l);
    const used = Object.keys(clip.cc ?? {});
    const ccs = [...CC_NAMED.map((x) => x.id), ...used.filter((id) => !CC_NAMED.some((x) => x.id === id)).sort((a, b) => +a - +b)];
    app.act.openMenu(cx, cy, [
      ...(at === "more" ? [] : [
        { id: "lane-vel", label: "Velocity", checked: is("vel"), run: () => pick("vel") },
        { id: "lane-chance", label: "Chance", checked: is("chance"), run: () => pick("chance") },
        "-" as const,
      ]),
      ...ccs.filter((id) => at !== "more" || !BAR_LANES.includes(`cc:${id}`)).map((id) => ({ id: `lane-cc-${id}`, label: ccName(id),
        hint: used.includes(id) ? "in use" : /^\d+$/.test(id) ? `CC ${id}` : undefined, checked: is(`cc:${id}`), run: () => pick(`cc:${id}`) })),
    ]);
  }

  // ---------- Pointer ----------
  function onDown(ev: React.PointerEvent) {
    if (ev.button !== 0) return;
    cv.current?.focus();
    const r = box.current!.getBoundingClientRect(), px = ev.clientX - r.left, py = ev.clientY - r.top;
    const { pitch, gridBottom } = geom();
    if (px < KEYS && py >= RULER && py < gridBottom) {
      // The keys: a click selects that pitch's notes and plays it, a drag down them a range, sideways the row height.
      const p0 = clamp(pitch(py), 0, 127);
      hearNote(p0);
      grab.current = { kind: "keys", x0: px, y0: py, p0, row0: ROW, idx0: topIdx, was: [...selIds], add: ev.shiftKey, mode: "" };
      (ev.target as HTMLElement).setPointerCapture(ev.pointerId);
      dragStarted(() => { grab.current = null; });
      return;
    }
    // A lane's name picks what the lane shows: Velocity, Chance (pick 27) or a controller lane (pick 2).
    const nameOf = px < KEYS ? laneAt(py) : null;
    if (nameOf) { laneMenu(r.left + 2, r.top + nameOf.y + 2, shownLanes.indexOf(nameOf.id)); return; }
    if (py >= gridBottom && py < gridBottom + BAR) return; // the bar: its own element takes the pointer
    const inLane = py >= gridBottom + BAR ? laneAt(py) : null;
    if (py >= gridBottom && !inLane) return;
    const drawing = app.st.rollDraw && editable;
    if (py < RULER && editable && stretchAt(px) && py > RULER / 2) {
      // Note Stretch (pick 42): drag a marker at either end of the selection to squeeze or stretch it.
      const sp = selSpan()!, end = stretchAt(px)!;
      grab.current = { kind: "stretch", end, a: sp[0], b: sp[1], x0: px, moved: false };
    } else if (py < RULER) {
      const lp = editable ? loopPart(px) : null;
      // The ruler (pick 73, Live's): a click moves the playhead, a drag down or up zooms, sideways scrolls.
      grab.current = lp && loop ? { kind: lp, x0: px, l0: [...loop] as [number, number], moved: false } : { kind: "ruler", x0: px, y0: py, v0, v1, moved: false };
    } else if (inLane && ccOf(inLane.id)) {
      if (!editable) return;
      const cc = ccOf(inLane.id)!, pts = ptsOf(cc), { x, tick } = geom();
      const i = pts.findIndex(([t, v]) => Math.abs(x(t + shift) - px) <= 4 && Math.abs(laneY(inLane, v) - py) <= 5);
      if (i >= 0) grab.current = { kind: "ccpt", lane: cc, rect: inLane, i, x0: px, y0: py, moved: false };
      else {
        const t = Math.max(0, Math.round((drawing || free(ev) ? tick(px) : snapT(tick(px), false)) - shift));
        grab.current = { kind: "ccdraw", lane: cc, rect: inLane, stroke: [[t, laneVal(inLane, py)]], lastX: px, moved: false };
        setDraft({ cc: { lane: cc, pts: mergeStroke(pts, grab.current.stroke) } });
      }
    } else if (inLane) {
      const what = inLane.id === "chance" ? "c" : free(ev) ? "r" : "v"; // Cmd-drag a velocity stem: its range (Live)
      if (drawing) { grab.current = { kind: "velpaint", lastX: px, moved: false, what: what === "c" ? "c" : "v", lane: inLane }; }
      else {
        const n = editable ? velAt(px) : null;
        if (!n) return;
        if (!selIds.has(n.id)) select([n.id]);
        grab.current = { kind: "vel", id: n.id, y0: py, v0: n.v, moved: false, what, span: inLane.hgt - 10 };
      }
    } else {
      const hit = noteAt(px, py);
      // Another selected clip's note: that clip becomes the one the roll edits (Live's Focus).
      if (!hit && others.length && onFocus) {
        const { x, y } = geom();
        const o2 = otherNotes.find((n) => py >= y(n.p) && py < y(n.p) + ROW && px >= x(n.s) - 1 && px <= x(n.e) + 1);
        if (o2) { onFocus(o2.clip); return; }
      }
      // Draw mode (pick 32, B): a click on a note takes it out, on the grid draws notes along the drag.
      if (drawing && hit) { write("Delete Note", [], [hit.n.id]); select([]); return; }
      if (drawing) {
        const p = keyed(clamp(pitch(py), 0, 127), free(ev)), made = new Map<number, Note>();
        grab.current = { kind: "paint", p, moved: true, made };
        paintAt(px, made, p);
        hearNote(p);
      } else if (hit && editable && free(ev) && hit.part === "move") {
        // Cmd-drag a note up or down: its velocity (pick 38, Live), the selected notes with it.
        if (!selIds.has(hit.n.id)) select([hit.n.id]);
        grab.current = { kind: "vel", id: hit.n.id, y0: py, v0: hit.n.v, moved: false, what: "v", span: 42 };
      } else if (hit && editable) {
        if (ev.shiftKey) { const next = new Set(selIds); if (next.has(hit.n.id)) next.delete(hit.n.id); else next.add(hit.n.id); select(next); }
        else if (!selIds.has(hit.n.id)) select([hit.n.id]);
        grab.current = { kind: hit.part, id: hit.n.id, x0: px, y0: py, t0: hit.n.t, p0: hit.n.p, copy: ev.altKey, moved: false };
        if (hit.part === "move") hearNote(hit.n.p, hit.n.v);
      } else {
        grab.current = { kind: "box", x0: px, y0: py, x1: px, y1: py, add: ev.shiftKey, moved: false };
      }
    }
    (ev.target as HTMLElement).setPointerCapture(ev.pointerId);
    dragStarted(() => { grab.current = null; setDraft({}); });
  }

  function onMove(ev: React.PointerEvent) {
    const gb = grab.current;
    const r = box.current!.getBoundingClientRect(), px = ev.clientX - r.left, py = ev.clientY - r.top;
    if (!gb) {
      const hit = noteAt(px, py), lp = py < RULER ? loopPart(px) : null;
      cv.current!.style.cursor = app.st.rollDraw && py >= RULER && px >= KEYS ? "crosshair"
        : hit?.part === "len" || hit?.part === "start" || lp === "loop-s" || lp === "loop-e" ? "ew-resize" : hit ? "grab" : "default";
      const under = py >= geom().gridBottom ? laneAt(py) : null, cc = under ? ccOf(under.id) : null;
      if (px < KEYS && py >= RULER && py < geom().gridBottom) cv.current!.style.cursor = "pointer";
      if (!hit && cc && px >= KEYS) {
        const t = geom().tick(px) - shift;
        info.dom(`${ccName(cc)} ${ccShown(cc, ccAt(ptsOf(cc), t))} at ${model.barsText(t + shift)} · drag to draw, drag a point to move it, double-click a point to delete it`);
        return;
      }
      info.dom(hit ? `${label(hit.n.p)} · velocity ${hit.n.v} · ${model.barsText(hit.n.t + shift)}${hit.n.lk || clip.nl ? " · locked for agents" : ""}`
        : under && px < KEYS ? `${laneName(under.id)}: click to show another lane here`
        : px < KEYS && py < RULER ? ""
        : px < KEYS ? `${label(clamp(geom().pitch(py), 0, 127))} · click to select its notes (Shift adds), drag down the keys for a range, drag sideways or Option-scroll for taller rows`
        : py < RULER ? "Click to move the playhead · drag down or up to zoom, sideways to scroll"
        : under ? under.id === "chance" ? "Drag a stem to set its note's chance" : "Drag a stem to set its note's velocity, Cmd-drag its range"
        : app.st.rollDraw ? "Draw mode (B): drag to draw notes, click a note to delete it" : "Double-click to add a note, drag to select");
      return;
    }
    const { tick, pitch } = geom(), off = free(ev);
    const per = (v1 - v0) / Math.max(1, r.width - KEYS);
    if (gb.kind === "box") {
      gb.x1 = px; gb.y1 = py; gb.moved ||= Math.abs(px - gb.x0) + Math.abs(py - gb.y0) > 3;
      const ta = tick(Math.min(gb.x0, px)) - shift, tb = tick(Math.max(gb.x0, px)) - shift;
      const pa = pitch(Math.max(gb.y0, py)), pb = pitch(Math.min(gb.y0, py));
      const inBox = notes.filter((n) => n.t < tb && n.t + n.d > ta && n.p >= pa && n.p <= pb).map((n) => n.id);
      select(gb.add ? [...selIds, ...inBox] : inBox);
      draw();
      return;
    }
    if (gb.kind === "vel") {
      gb.moved = true;
      const dv = (gb.y0 - py) / gb.span;
      const m = new Map<string, Note>();
      for (const n of base) {
        if (!selIds.has(n.id) && n.id !== gb.id) continue;
        if (gb.what === "c") m.set(n.id, { ...n, c: Math.round(clamp((n.c ?? 1) + dv, 0, 1) * 100) / 100 });
        else if (gb.what === "r") m.set(n.id, { ...n, r: clamp(Math.round((n.r ?? 0) - dv * 127), 0, n.v - 1) });
        else m.set(n.id, { ...n, v: clamp(n.v + Math.round(dv * 127), 1, 127) });
      }
      setDraft({ notes: m });
      const me = m.get(gb.id);
      if (me) info.drag(gb.what === "c" ? `Chance ${Math.round((me.c ?? 1) * 100)}%` : gb.what === "r" ? `Velocity ${me.v - (me.r ?? 0)} to ${me.v}` : `Velocity ${me.v}`);
      return;
    }
    if (gb.kind === "paint") { paintAt(px, gb.made, gb.p); return; }
    if (gb.kind === "ccdraw") {
      // Freehand: a point every few pixels along the stroke, thinned when it's written.
      if (Math.abs(px - gb.lastX) < 2 && gb.moved) return;
      gb.moved = true; gb.lastX = px;
      gb.stroke.push([Math.max(0, Math.round(geom().tick(px) - shift)), laneVal(gb.rect, py)]);
      setDraft({ cc: { lane: gb.lane, pts: mergeStroke(clip.cc?.[gb.lane] ?? [], gb.stroke) } });
      info.drag(`${ccName(gb.lane)} ${ccShown(gb.lane, laneVal(gb.rect, py))}`);
      return;
    }
    if (gb.kind === "ccpt") {
      if (!gb.moved && Math.abs(px - gb.x0) + Math.abs(py - gb.y0) < 3) return;
      gb.moved = true;
      const pts = [...(clip.cc?.[gb.lane] ?? [])], was = pts[gb.i];
      if (!was) return;
      const t = Math.max(0, snapT(was[0] + shift + (px - gb.x0) * per, off) - shift), v = laneVal(gb.rect, py);
      pts[gb.i] = [t, v];
      setDraft({ cc: { lane: gb.lane, pts: [...pts].sort((a, b) => a[0] - b[0]) } });
      info.drag(`${ccName(gb.lane)} ${ccShown(gb.lane, v)} · ${model.barsText(t + shift)}`);
      return;
    }
    if (gb.kind === "stretch") {
      gb.moved = true;
      const anchor = gb.end === "e" ? gb.a : gb.b, from = gb.end === "e" ? gb.b : gb.a;
      const to = snapT(from + shift + (px - gb.x0) * per, off) - shift;
      const f = (to - anchor) / (from - anchor);
      if (!(f > 0.01)) return;
      const m = new Map<string, Note>();
      for (const n of base) if (selIds.has(n.id)) m.set(n.id, { ...n, t: Math.max(0, Math.round(anchor + (n.t - anchor) * f)), d: Math.max(1, Math.round(n.d * f)) });
      setDraft({ notes: m });
      info.drag(`Stretch ${Math.round(f * 100)}%`);
      return;
    }
    if (gb.kind === "velpaint") {
      // Painted velocities (or chances): every note under the stroke takes the height under the pointer.
      const { x } = geom(), a = Math.min(gb.lastX, px) - 3, b = Math.max(gb.lastX, px) + 3;
      const val = laneVal(gb.lane, py);
      const m = new Map(draft.notes ?? []);
      for (const n of base) {
        const nx = x(n.t + shift);
        if (nx < a || nx > b) continue;
        m.set(n.id, gb.what === "c" ? { ...n, c: Math.round(val * 100) / 100 } : { ...n, v: clamp(Math.round(val * 127), 1, 127) });
      }
      gb.lastX = px; gb.moved = true;
      setDraft({ notes: m });
      return;
    }
    if (gb.kind === "ruler") {
      // Live's ruler: down zooms in around where it was grabbed, up out, sideways scrolls (pick 73).
      gb.moved ||= Math.abs(px - gb.x0) + Math.abs(py - gb.y0) > 3;
      if (!gb.moved) return;
      const gw = Math.max(1, r.width - KEYS), f = (gb.x0 - KEYS) / gw, at = gb.v0 + f * (gb.v1 - gb.v0);
      const l = (gb.v1 - gb.v0) / Math.exp(clamp(py - gb.y0, -400, 400) * 0.012);
      const a = at - f * l - ((px - gb.x0) / gw) * l;
      view(a, a + l);
      return;
    }
    if (gb.kind === "keys") {
      if (!gb.mode) {
        const dx = Math.abs(px - gb.x0), dy = Math.abs(py - gb.y0);
        if (dx > 4 && dx > dy) gb.mode = "zoom";
        else if (dy > 3) gb.mode = "select";
        else return;
      }
      if (gb.mode === "zoom") { rowZoom(gb.row0 + (px - gb.x0) / 6, gb.y0); return; }
      // A range of pitches: their notes selected (Shift adds them to what was selected).
      const p1 = clamp(pitch(py), 0, 127), lo = Math.min(gb.p0, p1), hi = Math.max(gb.p0, p1);
      const these = base.filter((n) => n.p >= lo && n.p <= hi).map((n) => n.id);
      select(gb.add ? [...new Set([...gb.was, ...these])] : these);
      info.drag(`${label(hi)} to ${label(lo)} · ${these.length} note${these.length === 1 ? "" : "s"}`);
      return;
    }
    if (gb.kind === "loop-s" || gb.kind === "loop-e" || gb.kind === "loop-move") {
      gb.moved = true;
      const dt = (px - gb.x0) * per, [a, l] = gb.l0;
      let next: [number, number];
      if (gb.kind === "loop-move") { const ns = snapT(a + dt + shift, off) - shift; next = [Math.max(0, ns), l]; }
      else if (gb.kind === "loop-s") { const ns = clamp(snapT(a + dt + shift, off) - shift, 0, a + l - step()); next = [ns, a + l - ns]; }
      else { const ne = Math.max(a + step(), snapT(a + l + dt + shift, off) - shift); next = [a, ne - a]; }
      setDraft({ loop: next });
      info.drag(`Loop ${model.barsText(next[0] + shift)} to ${model.barsText(next[0] + next[1] + shift)}`);
      return;
    }
    // Notes: move, length or start; the grabbed note leads, the other selected notes keep their place to it.
    if (!("id" in gb)) return;
    const lead = base.find((n) => n.id === gb.id);
    if (!lead) return;
    if (!gb.moved && Math.abs(px - gb.x0) + Math.abs(py - gb.y0) < 3) return;
    gb.moved = true;
    const ids = selIds.has(gb.id) ? selIds : new Set([gb.id]);
    const m = new Map<string, Note>();
    if (gb.kind === "move") {
      const t = snapT(lead.t + shift + (px - gb.x0) * per, off) - shift, dt = t - lead.t;
      // By rows, so a folded roll moves notes from row to row (to the next pitch with notes, or in the scale).
      const drow = Math.floor((py - RULER) / ROW) - Math.floor((gb.y0 - RULER) / ROW);
      for (const n of base) {
        if (!ids.has(n.id)) continue;
        const row = list[clamp((indexOf.get(n.p) ?? 0) + drow, 0, list.length - 1)] ?? n.p;
        const moved = { ...n, t: Math.max(0, n.t + dt), p: drow ? keyed(row, off) : n.p };
        m.set(gb.copy ? `copy:${n.id}` : n.id, gb.copy ? { ...moved, id: `copy:${n.id}` } : moved);
      }
      const nl = m.get(gb.copy ? `copy:${gb.id}` : gb.id);
      if (nl && nl.p !== (draft.notes?.get(gb.copy ? `copy:${gb.id}` : gb.id)?.p ?? lead.p)) hearNote(nl.p, nl.v);
      if (nl) info.drag(`${gb.copy ? "Copy " : ""}${noteName(nl.p)} · ${model.barsText(nl.t + shift)}`);
    } else if (gb.kind === "len") {
      const end = snapT(lead.t + lead.d + shift + (px - gb.x0) * per, off) - shift, dd = end - (lead.t + lead.d);
      for (const n of base) if (ids.has(n.id)) m.set(n.id, { ...n, d: Math.max(off ? 1 : step() / 4, n.d + dd) });
      const nl = m.get(gb.id);
      if (nl) info.drag(`Length ${fmtBars(nl.d, model.ticksPerBar(), (PPQ * 4) / model.sig()[1], true)}`);
    } else {
      const start = snapT(lead.t + shift + (px - gb.x0) * per, off) - shift, dt = start - lead.t;
      for (const n of base) {
        if (!ids.has(n.id)) continue;
        const t = clamp(n.t + dt, 0, n.t + n.d - 1);
        m.set(n.id, { ...n, t, d: n.t + n.d - t });
      }
    }
    setDraft({ notes: m });
  }

  function onUp() {
    const gb = grab.current;
    grab.current = null;
    if (gb) { dragEnded(); info.drag(""); }
    if (!gb) return;
    if (gb.kind === "ruler") { if (!gb.moved) app.act.locate(Math.max(0, app.snap(geom().tick(gb.x0), false))); return; }
    if (gb.kind === "keys") {
      if (gb.mode) return;
      // A click on a key: every note of that pitch selected (Live), Shift adds them.
      const these = base.filter((n) => n.p === gb.p0).map((n) => n.id);
      select(gb.add ? [...new Set([...gb.was, ...these])] : these);
      return;
    }
    if (gb.kind === "box") { if (!gb.moved && !gb.add) select([]); draw(); return; }
    if (gb.kind === "ccdraw") { writeCc(`Draw ${ccName(gb.lane)}`, gb.lane, mergeStroke(clip.cc?.[gb.lane] ?? [], gb.stroke, true)); return; }
    if (gb.kind === "ccpt") { if (gb.moved && draft.cc) writeCc(`Move ${ccName(gb.lane)} Point`, gb.lane, draft.cc.pts); else setDraft({}); return; }
    if (!gb.moved) { setDraft({}); return; }
    if (gb.kind === "loop-s" || gb.kind === "loop-e" || gb.kind === "loop-move") {
      const l = draft.loop;
      if (l && editable) undo.step("Move Loop", () => model.setMidiLoop(clip.id, l));
      return;
    }
    const m = draft.notes;
    if (gb.kind === "paint") {
      const ids = write(gb.made.size > 1 ? "Draw Notes" : "Add Note", [...gb.made.values()].map(({ id: _, ...n }) => n as Note));
      select(ids);
      return;
    }
    if (gb.kind === "stretch") { if (m && editable) write("Stretch Notes", [...m.values()]); else setDraft({}); return; }
    if (gb.kind === "velpaint") { if (m && editable) write(gb.what === "c" ? "Draw Chance" : "Draw Velocity", [...m.values()]); else setDraft({}); return; }
    if (!m || !editable || !("id" in gb)) { setDraft({}); return; }
    if (gb.kind === "move" && gb.copy) {
      const ids = write("Copy Notes", [...m.values()].map(({ id: _, ...n }) => n as Note));
      select(ids);
    } else {
      write(gb.kind === "vel" ? (gb.what === "c" ? "Change Chance" : gb.what === "r" ? "Change Velocity Range" : "Change Velocity") : gb.kind === "move" ? "Move Notes" : "Change Note Length", [...m.values()]);
      if (gb.kind === "len") { const nl = m.get(gb.id); if (nl) lastLen.current = nl.d; }
    }
  }

  function onDouble(ev: React.MouseEvent) {
    if (!editable) return;
    const r = box.current!.getBoundingClientRect(), px = ev.clientX - r.left, py = ev.clientY - r.top;
    if (py < RULER) { setZoom(null); return; }
    const dl = py >= geom().gridBottom ? laneAt(py) : null, dcc = dl && ccOf(dl.id);
    if (dl && dcc && px >= KEYS) {
      // Double-click a point: it goes (the click before it may have added one there: that goes too).
      const { x } = geom();
      const cur = clip.cc?.[dcc] ?? [];
      const i = cur.findIndex(([t, v]) => Math.abs(x(t + shift) - px) <= 4 && Math.abs(laneY(dl, v) - py) <= 5);
      if (i >= 0) writeCc(`Delete ${ccName(dcc)} Point`, dcc, cur.filter((_, k) => k !== i));
      return;
    }
    if (px < KEYS || py >= geom().gridBottom) return;
    const hit = noteAt(px, py);
    if (hit) { write("Delete Note", [], [hit.n.id]); select([]); return; }
    addNote(px, py, free(ev));
  }

  function onKey(ev: React.KeyboardEvent) {
    if (!editable) return;
    const ids = [...selIds];
    if ((ev.metaKey || ev.ctrlKey) && ev.code === "KeyA") { ev.preventDefault(); select(base.map((n) => n.id)); return; }
    // Z: the roll zoomed to the selected notes (or all of them), X: back (pick 39, Live).
    if ((ev.code === "KeyZ" || ev.code === "KeyX") && !ev.metaKey && !ev.ctrlKey && !ev.altKey && !ev.shiftKey) {
      ev.preventDefault();
      if (ev.code === "KeyX") { const back = zoomBack.current.pop(); setZoom(back ?? null); return; }
      const sel = base.filter((n) => selIds.has(n.id)), these = sel.length ? sel : base;
      if (!these.length) return;
      const a = Math.min(...these.map((n) => n.t)) + shift, b = Math.max(...these.map((n) => n.t + n.d)) + shift, pad = Math.max(PPQ / 4, (b - a) * 0.08);
      zoomBack.current.push(zoomed ?? null);
      view(a - pad, b + pad);
      const hi = Math.max(...these.map((n) => n.p)), lo = Math.min(...these.map((n) => n.p));
      setTop({ clip: clip.id, p: clamp(Math.round((hi + lo) / 2 + rows() / 2), rows() - 1, 127) });
      return;
    }
    if (ev.code === "KeyB" && !ev.metaKey && !ev.ctrlKey && !ev.altKey) { ev.preventDefault(); app.st.rollDraw = !app.st.rollDraw; app.ui.bump(); redraw((k) => k + 1); return; }
    if (!ids.length) return;
    const chosen = base.filter((n) => selIds.has(n.id));
    if ((ev.metaKey || ev.ctrlKey) && ev.code === "KeyD") {
      // Duplicate (pick 37): a copy right after the selection, selected.
      ev.preventDefault();
      const a = Math.min(...chosen.map((n) => n.t)), b = Math.max(...chosen.map((n) => n.t + n.d));
      const span = Math.ceil((b - a) / step()) * step();
      select(write("Duplicate Notes", chosen.map(({ id: _, ...n }) => ({ ...n, t: n.t + span }) as Note)));
      return;
    }
    if (ev.key === "0") {
      ev.preventDefault();
      const on = chosen.every((n) => n.off);
      write(on ? "Activate Notes" : "Deactivate Notes", chosen.map((n) => ({ ...n, off: !on })));
      return;
    }
    if (ev.key === "Delete" || ev.key === "Backspace") {
      ev.preventDefault();
      write(ids.length > 1 ? "Delete Notes" : "Delete Note", [], ids);
      select([]);
    } else if (ev.key === "ArrowUp" || ev.key === "ArrowDown") {
      ev.preventDefault();
      // In the project's scale (pick 26): a step in key; Shift an octave.
      const dir = ev.key === "ArrowUp" ? 1 : -1;
      const to = (p: number) => (ev.shiftKey ? p + 12 * dir : scaleStep(scale, p, dir as 1 | -1));
      if (chosen.some((n) => to(n.p) < 0 || to(n.p) > 127 || to(n.p) === n.p)) return;
      write("Transpose Notes", chosen.map((n) => ({ ...n, p: to(n.p) })));
      if (chosen.length === 1) hearNote(to(chosen[0].p), chosen[0].v);
    } else if ((ev.key === "ArrowLeft" || ev.key === "ArrowRight") && ev.shiftKey) {
      // Length from the keyboard (pick 36): a grid step, Option a 1/16 of one.
      ev.preventDefault();
      const dd = (ev.key === "ArrowRight" ? 1 : -1) * (ev.altKey ? step() / 16 : step());
      write("Change Note Length", chosen.map((n) => ({ ...n, d: Math.max(ev.altKey ? 1 : step() / 4, Math.round(n.d + dd)) })));
    } else if (ev.key === "ArrowLeft" || ev.key === "ArrowRight") {
      ev.preventDefault();
      const dt = (ev.key === "ArrowRight" ? 1 : -1) * step();
      if (chosen.some((n) => n.t + dt < 0)) return;
      write("Move Notes", chosen.map((n) => ({ ...n, t: n.t + dt })));
    }
  }

  function onMenu(ev: React.MouseEvent) {
    ev.preventDefault();
    if (!editable) return;
    const r = box.current!.getBoundingClientRect(), px = ev.clientX - r.left, py = ev.clientY - r.top;
    if (py >= geom().gridBottom) {
      const L = laneAt(py), cc = L && ccOf(L.id);
      if (!L) return;
      if (px < KEYS) { laneMenu(ev.clientX, ev.clientY, shownLanes.indexOf(L.id)); return; }
      if (cc) {
        const has = !!clip.cc?.[cc]?.length;
        app.act.openMenu(ev.clientX, ev.clientY, [
          { id: "cc-clear", label: `Clear ${ccName(cc)}`, disabled: !has, run: () => writeCc(`Clear ${ccName(cc)}`, cc, null) },
        ]);
        return;
      }
    }
    const hit = noteAt(px, py);
    if (hit && !selIds.has(hit.n.id)) select([hit.n.id]);
    const ids = hit && !selIds.has(hit.n.id) ? [hit.n.id] : [...selIds];
    const chosen = base.filter((n) => ids.includes(n.id));
    app.act.openMenu(ev.clientX, ev.clientY, [
      { id: "notes-select-all", label: "Select All Notes", keys: isMac ? "⌘A" : "Ctrl+A", run: () => select(base.map((n) => n.id)) },
      { id: "notes-quantize", label: "Quantize Notes to Grid", disabled: !chosen.length, run: () => {
        write("Quantize Notes", chosen.map((n) => ({ ...n, t: Math.max(0, snapT(n.t + shift, false) - shift) })));
      } },
      chosen.length && chosen.every((n) => n.lk)
        ? { id: "notes-unlock", label: chosen.length > 1 ? "Unlock Notes for Agents" : "Unlock Note for Agents", run: () => undo.step("Unlock Notes", () => { model.lockNotes(clip.id, ids, false); model.doc.commit(); }) }
        : { id: "notes-lock", label: chosen.length > 1 ? "Lock Notes for Agents" : "Lock Note for Agents", disabled: !chosen.length, run: () => undo.step("Lock Notes", () => { model.lockNotes(clip.id, ids, true); model.doc.commit(); }) },
      { id: "notes-off", label: chosen.length && chosen.every((n) => n.off) ? "Activate Notes" : "Deactivate Notes", keys: "0", disabled: !chosen.length,
        run: () => { const on = chosen.every((n) => n.off); write(on ? "Activate Notes" : "Deactivate Notes", chosen.map((n) => ({ ...n, off: !on }))); } },
      { id: "notes-delete", label: chosen.length > 1 ? "Delete Notes" : "Delete Note", disabled: !chosen.length, run: () => { write(chosen.length > 1 ? "Delete Notes" : "Delete Note", [], ids); select([]); } },
      "-",
      // On exactly these notes (recs 1 and 2 of the comment menu page): the agent reads them by id; none picked, the clip.
      ...app.act.pieceItems(chosen.length ? { k: "clip", clip: clip.id, dt: 0, dl: null, piece: { k: "notes", ids: chosen.map((n) => n.id) } }
        : { k: "clip", clip: clip.id, dt: 0, dl: model.clipEnd(clip) - clip.span.s }, { comment: true }),
    ]);
  }

  return (
    <div ref={box} id="piano-roll" data-rows={list.length} data-draw={app.st.rollDraw ? 1 : 0} data-notes={notes.length} data-selected={selIds.size} data-view={`${Math.round(v0)}:${Math.round(v1)}`} data-top={topP} data-row={ROW}
      className="flex-1 min-w-0 relative overflow-hidden bg-page">
      {others.length > 0 && (
        // The selected clips by track, over the ruler: the focused one lit; a click focuses another (pick 14).
        <div className="absolute right-1.5 top-[3px] z-[1] flex gap-1" role="group" aria-label="Clips in the piano roll">
          {[clip, ...others].sort((a, b) => a.span.s - b.span.s).map((c) => {
            const t = model.track(c.span.t);
            return <button key={c.id} type="button" data-roll-clip={c.id} aria-pressed={c.id === clip.id} onClick={() => onFocus?.(c.id)}
              className={`h-[18px] px-1.5 border-0 rounded-1 text-xs inline-flex items-center gap-1 ${c.id === clip.id ? "bg-fill-2 text-fg" : "bg-fill-2 text-fg-2"}`}>
              <span className="size-2 rounded-1" style={{ background: t ? app.trackColor(t) : C.sel }} />{t?.name ?? "MIDI"}{[clip, ...others].filter((o) => o.span.t === c.span.t).length > 1 ? ` · ${model.barsText(c.span.s)}` : ""}
            </button>;
          })}
        </div>
      )}
      <LaneBar shown={shownLanes} bottom={lanesH} onToggle={toggleLane} onMore={(x, y) => laneMenu(x, y, "more")}
        onSize={(lh) => {
          // Each lane 30 px or more; the grid keeps eight rows.
          app.st.rollLaneH = clamp(Math.round(lh), LANE_MIN, Math.min(LANE_MAX, laneMax(app.st.rollLanes.length)));
          app.ui.bump(); redraw((k) => k + 1);
        }} laneH={LH} onSized={() => keepRollPrefs(app.st)} />
      <canvas ref={cv} tabIndex={0} className="absolute inset-0 touch-none outline-none" aria-label={`Piano roll of ${clip.name}: ${notes.length} notes`} role="img"
        onPointerDown={onDown} onPointerMove={onMove} onPointerUp={onUp} onPointerCancel={onUp} onDoubleClick={onDouble} onContextMenu={onMenu} onKeyDown={onKey}
        onPointerLeave={() => { if (!grab.current) info.dom(""); }} />
    </div>
  );
}

/**
 * The bar over the lanes (Leo 2026-11-29, pick 74; Live 12's lane buttons, Bitwig's expressions): a button per lane
 * (on shows it, at most two; off hides it), More for the other controller lanes, and its free part drags the lanes
 * taller or shorter (double-click: back to 52 px).
 */
function LaneBar({ shown, bottom, laneH, onToggle, onMore, onSize, onSized }: {
  shown: RollLane[]; bottom: number; laneH: number; onToggle: (l: RollLane) => void; onMore: (x: number, y: number) => void;
  onSize: (laneH: number) => void; onSized: () => void;
}) {
  const extra = shown.find((l) => !BAR_LANES.includes(l));
  const btn = "h-[16px] px-1.5 border-0 rounded-1 text-xs whitespace-nowrap inline-flex items-center flex-none";
  return (
    <div id="roll-lanes" role="toolbar" aria-label="Lanes under the piano roll" data-lanes={shown.join(" ")}
      className="absolute left-0 right-0 z-[1] flex items-center gap-1 pl-1 pr-1 cursor-row-resize touch-none"
      style={{ bottom, height: BAR }}
      data-info="Lanes under the notes: click a name to show or hide it, drag here to make them taller or shorter"
      onPointerDown={(ev) => {
        if (ev.button !== 0 || (ev.target as HTMLElement).closest("button") || !shown.length) return;
        const el = ev.currentTarget, y0 = ev.clientY, h0 = laneH, n = shown.length;
        el.setPointerCapture(ev.pointerId);
        const move = (e: PointerEvent) => { onSize(h0 + (y0 - e.clientY) / n); info.drag(`Lanes ${Math.round(h0 + (y0 - e.clientY) / n)} px`); };
        const up = () => { el.removeEventListener("pointermove", move); el.removeEventListener("pointerup", up); el.removeEventListener("pointercancel", up); dragEnded(); info.drag(""); onSized(); };
        el.addEventListener("pointermove", move); el.addEventListener("pointerup", up); el.addEventListener("pointercancel", up);
        dragStarted(up);
      }}
      onDoubleClick={(ev) => { if ((ev.target as HTMLElement).closest("button")) return; onSize(52); onSized(); }}>
      {BAR_LANES.map((l) => (
        <ToggleButton key={l} data-lane={l} isSelected={shown.includes(l)} onChange={() => onToggle(l)}
          className={`${btn} ${shown.includes(l) ? "bg-accent text-white" : "bg-fill-3 text-fg-2 hover:brightness-125"}`}>{laneName(l)}</ToggleButton>
      ))}
      <button type="button" data-lane="more" aria-haspopup="menu" onClick={(ev) => { const b = ev.currentTarget.getBoundingClientRect(); onMore(b.left, b.top); }}
        className={`${btn} ${extra ? "bg-accent text-white" : "bg-fill-3 text-fg-2 hover:brightness-125"}`}>{extra ? `${laneName(extra)} ▾` : "More ▾"}</button>
      <span className="flex-1 flex justify-center" aria-hidden="true"><i className="block w-7 h-px bg-fg-3" /></span>
    </div>
  );
}
