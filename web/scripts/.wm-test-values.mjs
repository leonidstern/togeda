const dbToPos = (db) => db <= -60 ? 0 : db >= 0 ? 0.8 + Math.min(db, 6) / 6 * 0.2 : 0.8 * (1 + db / 60);
const posToDb = (p) => p <= 1e-3 ? -60 : p >= 0.8 ? (p - 0.8) / 0.2 * 6 : (p / 0.8 - 1) * 60;
const fmtDb = (db) => db <= -60 ? "-inf dB" : `${db > 0 ? "+" : ""}${db.toFixed(1)} dB`;
const plural = (n, one, many = `${one}s`) => `${n} ${n === 1 ? one : many}`;
const fmtPan = (p) => Math.abs(p) < 5e-3 ? "C" : `${p < 0 ? "L" : "R"}${Math.round(Math.abs(p) * 50)}`;
function fmtBars(t, tpb, beat, length = false) {
  const o = length ? 0 : 1, bars = Math.floor(t / tpb), rest = t - bars * tpb;
  const beats = Math.floor(rest / beat), six = Math.floor((rest - beats * beat) / (beat / 4));
  return `${bars + o}.${beats + o}.${six + o}`;
}
function parseBars(s, tpb, beat, length = false) {
  const parts = s.trim().split(/[.:\s]+/).map(Number);
  if (!parts.length || parts.length > 3 || parts.some((n) => !Number.isFinite(n) || n < 0)) return null;
  const o = length ? 0 : 1, [bar, b = o, six = o] = parts;
  if (!length && (bar < 1 || b < 1 || six < 1)) return null;
  return (bar - o) * tpb + (b - o) * beat + (six - o) * (beat / 4);
}
const meterPct = (peak) => peak <= 1e-3 ? 0 : Math.max(0, Math.min(100, (20 * Math.log10(peak) + 60) / 66 * 100));
export {
  dbToPos,
  fmtBars,
  fmtDb,
  fmtPan,
  meterPct,
  parseBars,
  plural,
  posToDb
};
