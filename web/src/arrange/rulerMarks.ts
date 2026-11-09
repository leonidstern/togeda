// The numbers on a bars ruler (the timeline's and the Clip View's), at any zoom.
//
// Zoomed out, every bar or every few bars gets its number. Zoomed in, the
// beats ("3.2"), then the eighths and sixteenths ("3.1.3") get theirs once
// they have room, as in Live. Whatever the zoom, the position at the ruler's
// left edge stays on it (`held`), so a ruler zoomed in past its marks still
// says where it is.

/** One signature's stretch: its first bar (0 is bar 1), its first tick, ticks per bar and per beat. */
export type RulerSig = { bar: number; tick: number; tpb: number; beat: number };
/** A numbered place: its tick and what it says; `sub` when it is inside a bar. */
export type RulerMark = { t: number; text: string; sub: boolean };

/** Pixels at least between the end of one number inside a bar and the next, so the ruler stays calm. */
const GAP = 20;

/**
 * The numbered marks from tick t0 to t1 at `px` pixels a tick, and the mark the
 * left edge is in (`held`, the last one at or before t0). `room` is a text's width.
 */
export function rulerMarks(sigs: RulerSig[], t0: number, t1: number, px: number, room: (text: string) => number): { marks: RulerMark[]; held: RulerMark | null } {
  const marks: RulerMark[] = [];
  let held: RulerMark | null = null;
  sigs.forEach((sg, i) => {
    const end = i + 1 < sigs.length ? sigs[i + 1].tick : Infinity;
    if (end <= t0 || sg.tick > t1) return;
    const { tpb, beat } = sg, six = beat / 4, beats = Math.round(tpb / beat);
    // Bars: every bar, or every few when they are close (36 px, as before).
    const every = Math.max(1, Math.ceil(36 / (tpb * px)));
    // Inside a bar, the finest step whose numbers fit: sixteenths, eighths, beats, half bars.
    const last = String(sg.bar + Math.floor((Math.min(end, t1) - sg.tick) / tpb) + 1);
    const steps: [number, string][] = [[six, `${last}.8.8`], [six * 2, `${last}.8.8`], [beat, `${last}.8`]];
    if (beats > 2 && beats % 2 === 0) steps.push([beat * (beats / 2), `${last}.8`]);
    const step = every > 1 ? tpb * every : steps.find(([s, sample]) => s < tpb && s * px >= room(sample) + GAP)?.[0] ?? tpb;
    const mark = (t: number): RulerMark => {
      const into = t - sg.tick, b = Math.floor(into / tpb + 1e-9), inBar = into - b * tpb, bar = String(sg.bar + b + 1);
      const sub = inBar > 1e-6 && tpb - inBar > 1e-6;
      if (!sub) return { t, text: bar, sub };
      const bt = Math.floor(inBar / beat + 1e-9), s = Math.round((inBar - bt * beat) / six);
      return { t, text: s === 0 ? `${bar}.${bt + 1}` : `${bar}.${bt + 1}.${s + 1}`, sub }; // a beat reads 3.2 among sixteenths too, as in Live
    };
    // Numbered bars are the song's bars 1, 1 + every, 1 + 2 × every …; the steps count from the first of them here.
    const origin = sg.tick + (step > tpb ? (Math.ceil(sg.bar / every) * every - sg.bar) * tpb : 0);
    for (let t = origin + Math.max(0, Math.ceil((t0 - origin) / step - 1e-9)) * step; t < end && t <= t1; t += step) {
      // No number squeezed against the next signature's first bar.
      if ((end - t) * px < 14) break;
      marks.push(mark(t));
    }
    if (t0 >= sg.tick && t0 < end) {
      const before = origin + Math.floor((t0 - origin) / step + 1e-9) * step;
      held = mark(before >= sg.tick ? before : sg.tick);
    }
  });
  return { marks, held };
}
