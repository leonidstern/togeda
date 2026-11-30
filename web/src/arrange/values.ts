// Value laws and labels shared by the shell and the panels.

// Meter slider law: 0 dB at 80 % of the travel, +6 dB at the end, -60 dB (off) at the start.
export const dbToPos = (db: number) => (db <= -60 ? 0 : db >= 0 ? 0.8 + (Math.min(db, 6) / 6) * 0.2 : 0.8 * (1 + db / 60));
export const posToDb = (p: number) => (p <= 0.001 ? -60 : p >= 0.8 ? ((p - 0.8) / 0.2) * 6 : (p / 0.8 - 1) * 60);
export const fmtDb = (db: number) => (db <= -60 ? "-inf dB" : `${db > 0 ? "+" : ""}${db.toFixed(1)} dB`);
/** "1 clip", "3 clips"; `many` for the rest ("2 matches"). */
export const plural = (n: number, one: string, many = `${one}s`) => `${n} ${n === 1 ? one : many}`;
export const fmtPan = (p: number) => (Math.abs(p) < 0.005 ? "C" : `${p < 0 ? "L" : "R"}${Math.round(Math.abs(p) * 50)}`);
/** Bars.beats.sixteenths: a position counts from 1.1.1, a length from 0.0.0 (as Live). */
export function fmtBars(t: number, tpb: number, beat: number, length = false): string {
  const o = length ? 0 : 1, bars = Math.floor(t / tpb), rest = t - bars * tpb;
  const beats = Math.floor(rest / beat), six = Math.floor((rest - beats * beat) / (beat / 4));
  return `${bars + o}.${beats + o}.${six + o}`;
}
/** Reads what fmtBars writes; missing parts count as their first value ("3" is bar 3). */
export function parseBars(s: string, tpb: number, beat: number, length = false): number | null {
  const parts = s.trim().split(/[.:\s]+/).map(Number);
  if (!parts.length || parts.length > 3 || parts.some((n) => !Number.isFinite(n) || n < 0)) return null;
  const o = length ? 0 : 1, [bar, b = o, six = o] = parts;
  if (!length && (bar < 1 || b < 1 || six < 1)) return null;
  return (bar - o) * tpb + (b - o) * beat + (six - o) * (beat / 4);
}
export const meterPct = (peak: number) => (peak <= 0.001 ? 0 : Math.max(0, Math.min(100, ((20 * Math.log10(peak) + 60) / 66) * 100)));
