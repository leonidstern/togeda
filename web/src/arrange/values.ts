// Value laws and labels shared by the shell and the panels.

// Meter slider law: 0 dB at 80 % of the travel, +6 dB at the end, -60 dB (off) at the start.
export const dbToPos = (db: number) => (db <= -60 ? 0 : db >= 0 ? 0.8 + (Math.min(db, 6) / 6) * 0.2 : 0.8 * (1 + db / 60));
export const posToDb = (p: number) => (p <= 0.001 ? -60 : p >= 0.8 ? ((p - 0.8) / 0.2) * 6 : (p / 0.8 - 1) * 60);
