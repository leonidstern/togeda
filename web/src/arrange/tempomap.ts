// The tempo map (Leo 2026-10-28, gap plan step 4; ENG-26): the song's tempo
// from tick 0 (the project's tempo) changing at tempo points, each either a
// step (the new tempo from that tick) or a ramp (a straight glide in BPM from
// the point before, over the ticks between them, as Pro Tools' and Logic's
// linear tempo curves). Time signature changes sit on bar lines and are kept
// by bar number, so the bars after one stay whole when an earlier one changes.
//
// Frames are worked out per segment from its own start, never by adding up
// blocks (ENG-26), so bar 500 lands on the same frame on every machine. No
// imports: scripts/tempo-map-test.mjs loads this file on its own.

export const PPQ = 960;

/** A tempo point: from `tick` the tempo is `bpm`; `ramp` glides to it from the point before instead of jumping. */
export type TempoPoint = { id: string; tick: number; bpm: number; ramp: boolean };
/** A time signature change on the first beat of bar `bar` (0 is the song's first bar, which uses the project's signature). */
export type SigChange = { id: string; bar: number; n: number; d: number };
/** Where a tick is in bars: the bar (0-based), the beat in it (0-based), ticks into that beat, and the bar's signature. */
export type BarPos = { bar: number; beat: number; ticks: number; n: number; d: number };

type Seg = { t0: number; t1: number; f0: number; b0: number; b1: number };
type SigSeg = { bar: number; tick: number; n: number; d: number; tpb: number };

export const MIN_BPM = 20, MAX_BPM = 999;
export const ticksPerBar = (n: number, d: number) => (PPQ * 4 * n) / d;

export class TempoMap {
  /** Points after tick 0, in order (one per tick). */
  readonly points: readonly TempoPoint[];
  /** Signature changes after bar 0, in order (one per bar). */
  readonly sigs: readonly SigChange[];
  private segs: Seg[] = [];
  private sigSegs: SigSeg[] = [];
  /** Frames per second. */
  constructor(readonly bpm0: number, points: readonly TempoPoint[], readonly rate: number,
    readonly sig0: readonly [number, number] = [4, 4], sigs: readonly SigChange[] = []) {
    const byTick = new Map<number, TempoPoint>();
    for (const p of [...points].sort((a, b) => a.tick - b.tick || (a.id < b.id ? -1 : 1)))
      if (p.tick > 0 && Number.isFinite(p.tick) && p.bpm >= MIN_BPM && p.bpm <= MAX_BPM) byTick.set(p.tick, p);
    this.points = [...byTick.values()];
    let t = 0, f = 0, b = bpm0;
    for (const p of this.points) {
      const seg: Seg = { t0: t, t1: p.tick, f0: f, b0: b, b1: p.ramp ? p.bpm : b };
      this.segs.push(seg);
      f += this.span(seg, p.tick);
      t = p.tick; b = p.bpm;
    }
    this.segs.push({ t0: t, t1: Infinity, f0: f, b0: b, b1: b });

    const byBar = new Map<number, SigChange>();
    for (const s of [...sigs].sort((a, b) => a.bar - b.bar || (a.id < b.id ? -1 : 1)))
      if (Number.isInteger(s.bar) && s.bar > 0) byBar.set(s.bar, s);
    this.sigs = [...byBar.values()];
    let bar = 0, tick = 0, [n, d] = sig0;
    this.sigSegs.push({ bar, tick, n, d, tpb: ticksPerBar(n, d) });
    for (const s of this.sigs) {
      tick += (s.bar - bar) * ticksPerBar(n, d);
      bar = s.bar; n = s.n; d = s.d;
      this.sigSegs.push({ bar, tick, n, d, tpb: ticksPerBar(n, d) });
    }
  }

  /** Whether the tempo never changes (one tempo for the whole song). */
  get steady(): boolean { return this.points.length === 0; }
  /** Whether the signature never changes. */
  get oneSig(): boolean { return this.sigs.length === 0; }

  // A segment's frames from its start to tick t (t0 <= t <= t1).
  private span(s: Seg, t: number): number {
    const dt = t - s.t0, k = (s.b1 - s.b0) / (s.t1 - s.t0);
    if (!Number.isFinite(k) || Math.abs(k * dt) < 1e-9 * s.b0) return (dt * 60 * this.rate) / (s.b0 * PPQ);
    // 60 / PPQ seconds per beat-tick at b(t) = b0 + k (t - t0): the integral is ln(b(t) / b0) / k.
    return ((60 * this.rate) / PPQ) * (Math.log((s.b0 + k * dt) / s.b0) / k);
  }
  private segAtTick(t: number): Seg {
    const s = this.segs;
    let lo = 0, hi = s.length - 1;
    while (lo < hi) { const m = (lo + hi + 1) >> 1; if (s[m].t0 <= t) lo = m; else hi = m - 1; }
    return s[lo];
  }
  private segAtFrame(f: number): Seg {
    const s = this.segs;
    let lo = 0, hi = s.length - 1;
    while (lo < hi) { const m = (lo + hi + 1) >> 1; if (s[m].f0 <= f) lo = m; else hi = m - 1; }
    return s[lo];
  }

  /** The frame tick `t` plays on (not rounded). Before tick 0 the project's tempo runs on. */
  frameAt(t: number): number {
    if (t <= 0) return (t * 60 * this.rate) / (this.bpm0 * PPQ);
    const s = this.segAtTick(t);
    return s.f0 + this.span(s, t);
  }
  /** The tick heard on frame `f` (not rounded). */
  tickAt(f: number): number {
    if (f <= 0) return (f * this.bpm0 * PPQ) / (60 * this.rate);
    const s = this.segAtFrame(f), df = f - s.f0;
    const k = (s.b1 - s.b0) / (s.t1 - s.t0);
    const lin = s.t0 + (df * s.b0 * PPQ) / (60 * this.rate);
    if (!Number.isFinite(k) || Math.abs(k) < 1e-12) return lin;
    const t = s.t0 + (s.b0 * (Math.exp((df * PPQ * k) / (60 * this.rate)) - 1)) / k;
    return Number.isFinite(t) ? t : lin;
  }
  /** Frames from tick a to tick b. */
  frames(a: number, b: number): number { return this.frameAt(b) - this.frameAt(a); }
  /** The tempo at tick t (a ramp's value part way along it). */
  bpmAt(t: number): number {
    if (t <= 0) return this.bpm0;
    const s = this.segAtTick(t);
    return s.b0 === s.b1 ? s.b0 : s.b0 + ((s.b1 - s.b0) * (t - s.t0)) / (s.t1 - s.t0);
  }
  /** The tempo in force just before tick t (the value a step at t replaces). */
  bpmBefore(t: number): number {
    if (t <= 0) return this.bpm0;
    // The segment that ends at or after t and starts before it, read at t itself: no step back to sample (a ramp gives its end value).
    const s = this.segs;
    let lo = 0, hi = s.length - 1;
    while (lo < hi) { const m = (lo + hi + 1) >> 1; if (s[m].t0 < t) lo = m; else hi = m - 1; }
    const g = s[lo];
    return g.b0 === g.b1 ? g.b0 : g.b0 + ((g.b1 - g.b0) * (Math.min(t, g.t1) - g.t0)) / (g.t1 - g.t0);
  }
  /** Whether the tempo is the same all the way from tick a to tick b. */
  steadyOver(a: number, b: number): boolean { return !this.between(a, b).length && this.bpmAt(a) === this.bpmAt(b); }
  /** The tempo points that change anything between ticks a and b (for render keys). */
  between(a: number, b: number): TempoPoint[] { return this.points.filter((p) => p.tick > a && p.tick < b); }
  /** A short text that changes whenever the map does. */
  sig(): string {
    return `${this.bpm0}|${this.points.map((p) => `${p.tick}:${p.bpm}${p.ramp ? "r" : ""}`).join(",")}|${this.sig0.join("/")}|${this.sigs.map((s) => `${s.bar}:${s.n}/${s.d}`).join(",")}`;
  }

  // ---------- Bars ----------

  private sigSegAtTick(t: number): SigSeg {
    const s = this.sigSegs;
    let lo = 0, hi = s.length - 1;
    while (lo < hi) { const m = (lo + hi + 1) >> 1; if (s[m].tick <= t) lo = m; else hi = m - 1; }
    return s[lo];
  }
  private sigSegAtBar(bar: number): SigSeg {
    const s = this.sigSegs;
    let lo = 0, hi = s.length - 1;
    while (lo < hi) { const m = (lo + hi + 1) >> 1; if (s[m].bar <= bar) lo = m; else hi = m - 1; }
    return s[lo];
  }
  /** The signature at tick t. */
  sigAt(t: number): [number, number] { const s = this.sigSegAtTick(Math.max(0, t)); return [s.n, s.d]; }
  /** Ticks in the bar at tick t. */
  ticksPerBarAt(t: number): number { return this.sigSegAtTick(Math.max(0, t)).tpb; }
  /** Ticks in a beat at tick t (the signature's note value). */
  beatTicksAt(t: number): number { return (PPQ * 4) / this.sigSegAtTick(Math.max(0, t)).d; }
  /** Where bar `bar` (0-based, may be fractional) starts, in ticks. */
  tickOfBar(bar: number): number {
    const s = this.sigSegAtBar(Math.max(0, bar));
    return bar < 0 ? bar * this.sigSegs[0].tpb : s.tick + (bar - s.bar) * s.tpb;
  }
  /** The bar (0-based, fractional) tick t is in. */
  barAt(t: number): number {
    if (t < 0) return t / this.sigSegs[0].tpb;
    const s = this.sigSegAtTick(t);
    return s.bar + (t - s.tick) / s.tpb;
  }
  /** Where tick t is in bars and beats. */
  pos(t: number): BarPos {
    const s = t < 0 ? this.sigSegs[0] : this.sigSegAtTick(t);
    const into = t - s.tick, bar = s.bar + Math.floor(into / s.tpb), inBar = into - Math.floor(into / s.tpb) * s.tpb;
    const bt = (PPQ * 4) / s.d, beat = Math.floor(inBar / bt);
    return { bar, beat, ticks: inBar - beat * bt, n: s.n, d: s.d };
  }
  /** The start of the bar holding tick t. */
  barStart(t: number): number { return this.tickOfBar(Math.floor(this.barAt(t) + 1e-9)); }
  /** Where each signature starts: bar, tick and signature, the song's own first. */
  sigStarts(): { bar: number; tick: number; n: number; d: number }[] { return this.sigSegs.map(({ bar, tick, n, d }) => ({ bar, tick, n, d })); }
}

/** One tempo for the whole song, as projects without a map have. */
export const steadyMap = (bpm: number, rate: number, sig: readonly [number, number] = [4, 4]) => new TempoMap(bpm, [], rate, sig);
