// Value laws and labels shared by the shell and the panels.

// Meter slider law: 0 dB at 80 % of the travel, +6 dB at the end, -60 dB (off) at the start.
export const dbToPos = (db: number) => (db <= -60 ? 0 : db >= 0 ? 0.8 + (Math.min(db, 6) / 6) * 0.2 : 0.8 * (1 + db / 60));
export const posToDb = (p: number) => (p <= 0.001 ? -60 : p >= 0.8 ? ((p - 0.8) / 0.2) * 6 : (p / 0.8 - 1) * 60);
export const fmtDb = (db: number) => (db <= -60 ? "-inf dB" : `${db > 0 ? "+" : ""}${db.toFixed(1)} dB`);
export const fmtPan = (p: number) => (Math.abs(p) < 0.005 ? "C" : `${p < 0 ? "L" : "R"}${Math.round(Math.abs(p) * 50)}`);
export const meterPct = (peak: number) => (peak <= 0.001 ? 0 : Math.max(0, Math.min(100, ((20 * Math.log10(peak) + 60) / 66) * 100)));
