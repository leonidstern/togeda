// Recording MIDI from a controller, and Capture (Leo 2026-11-28, pick 1). What a controller plays reaches the
// page through the Togeda app (bridge "midi", with how long ago each message came in) and, at the same time, the
// armed MIDI track's instrument (bridge "midiThru"). Record keeps it where it was heard; Capture keeps the last
// thing played without Record, as Live's Capture MIDI and Logic's Capture as Recording: played along with the
// song it lands where it was played, played while stopped it starts on the playhead's bar at the project's tempo.

export type Played = { at: number; tick: number | null; d: number[] };
export type TakeNote = { p: number; t: number; d: number; v: number };
export type Take = { notes: TakeNote[]; cc: Record<string, [number, number][]>; s: number; e: number };

const KEEP_MS = 10 * 60_000, KEEP_MAX = 50_000, GAP_MS = 10_000;

/** Everything played lately (10 minutes at most): Capture takes the last phrase of it. */
export class PlayedBuffer {
  private buf: Played[] = [];
  add(p: Played) {
    this.buf.push(p);
    const old = p.at - KEEP_MS;
    let k = 0;
    while (k < this.buf.length && (this.buf[k].at < old || this.buf.length - k > KEEP_MAX)) k++;
    if (k) this.buf.splice(0, k);
  }
  clear() { this.buf = []; }
  get size() { return this.buf.length; }
  /**
   * The last phrase: back from the newest message while each is within 10 s of the next and was played the same
   * way (all with the song playing, or all stopped). Starts on a note on, so a phrase never begins mid-note.
   */
  phrase(): Played[] {
    const b = this.buf;
    if (!b.length) return [];
    const playing = b[b.length - 1].tick !== null;
    let i = b.length - 1;
    while (i > 0 && b[i - 1].at > b[i].at - GAP_MS && (b[i - 1].tick !== null) === playing) i--;
    while (i < b.length && !isOn(b[i].d)) i++;
    return b.slice(i);
  }
}

const isOn = (d: number[]) => (d[0] & 0xf0) === 0x90 && (d[2] ?? 0) > 0;
const isOff = (d: number[]) => (d[0] & 0xf0) === 0x80 || ((d[0] & 0xf0) === 0x90 && (d[2] ?? 0) === 0);

/**
 * Messages at ticks → notes and controller lanes (ticks on the song). A note still held at the end ends at `end`;
 * a note off with no note on is left out. Control changes 0-119 and pitch bend become lanes (ccLanes.ts values).
 */
export function toTake(evs: { tick: number; d: number[] }[], end: number): Take {
  const notes: TakeNote[] = [], cc: Record<string, [number, number][]> = {};
  const held = new Map<number, { t: number; v: number }>();
  const sorted = [...evs].sort((a, b) => a.tick - b.tick);
  for (const { tick, d } of sorted) {
    const k = d[0] & 0xf0;
    if (isOn(d)) {
      const was = held.get(d[1]);
      if (was) notes.push({ p: d[1], t: was.t, d: Math.max(1, Math.round(tick - was.t)), v: was.v }); // the same key again: the last one ends
      held.set(d[1], { t: tick, v: d[2] });
    } else if (isOff(d)) {
      const was = held.get(d[1]);
      if (was) { notes.push({ p: d[1], t: was.t, d: Math.max(1, Math.round(tick - was.t)), v: was.v }); held.delete(d[1]); }
    } else if (k === 0xb0 && d.length > 2 && d[1] <= 119) (cc[String(d[1])] ??= []).push([tick, d[2] / 127]);
    else if (k === 0xe0 && d.length > 2) (cc.pb ??= []).push([tick, ((d[2] << 7) | d[1]) / 16383]);
  }
  for (const [p, was] of held) notes.push({ p, t: was.t, d: Math.max(1, Math.round(end - was.t)), v: was.v });
  notes.sort((a, b) => a.t - b.t || a.p - b.p);
  for (const n of notes) n.t = Math.max(0, Math.round(n.t));
  const ticks = [...notes.flatMap((n) => [n.t, n.t + n.d]), ...Object.values(cc).flat().map((p) => p[0])];
  return { notes, cc, s: ticks.length ? Math.min(...ticks) : 0, e: ticks.length ? Math.max(...ticks) : 0 };
}

/** Played while stopped: milliseconds from the phrase's first note → ticks from `start` at `ticksPerMs`. */
export function placeStopped(ph: Played[], start: number, ticksPerMs: number): { tick: number; d: number[] }[] {
  if (!ph.length) return [];
  const t0 = ph[0].at;
  return ph.map((p) => ({ tick: start + (p.at - t0) * ticksPerMs, d: p.d }));
}
