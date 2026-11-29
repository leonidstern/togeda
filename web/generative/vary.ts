// Variations (Leo 2026-11-28, "do recs" 2): any notes made busier or sparser, with ghost notes, moved
// accents, rotated, swung, or one bar of a loop made a little different. Pure and seeded: the same
// seed, the same variation.
import { seeded, type NoteIn } from "./common";

export type Vary = { busier?: number; sparser?: number; ghosts?: number; accents?: "beats" | "offbeats" | "shift"; rotate?: number; swing?: number; bar?: number; seed?: number };
const clampV = (v: number) => Math.max(1, Math.min(127, Math.round(v)));
export function vary(notes: NoteIn[], v: Vary, bars: number): NoteIn[] {
  const rand = seeded((v.seed ?? 1) * 131 + 5);
  const inBar = (n: NoteIn) => v.bar === undefined || Math.floor(n.at / 4) === v.bar - 1;
  let out = notes.map((n) => ({ ...n }));
  // Rotate: every note (in the bar) moves by n 16ths, wrapping inside its bar.
  if (v.rotate) out = out.map((n) => { if (!inBar(n)) return n; const b = Math.floor(n.at / 4); return { ...n, at: b * 4 + ((((n.at - b * 4) + v.rotate! / 4) % 4) + 4) % 4 }; });
  // Sparser: drop that share of the notes off the beat (the beat holds the groove).
  if (v.sparser) out = out.filter((n) => !inBar(n) || Math.abs(n.at - Math.round(n.at)) < 0.01 || rand() >= v.sparser!);
  // Busier: copy that share of notes onto the next free 16th (same pitch, a little softer).
  if (v.busier) {
    const taken = new Set(out.map((n) => `${n.pitch}@${Math.round(n.at * 4)}`)), add: NoteIn[] = [];
    for (const n of out) if (inBar(n) && rand() < v.busier) { const s = Math.round(n.at * 4) + 1; if (s < bars * 16 && !taken.has(`${n.pitch}@${s}`)) { taken.add(`${n.pitch}@${s}`); add.push({ ...n, at: s / 4, velocity: clampV((n.velocity ?? 100) * 0.8) }); } }
    out = [...out, ...add];
  }
  // Ghost notes: soft copies of the snare (or clap, rim) a 16th before some of its hits.
  // (A one-sound track, a kit's own Snare or Clap playing C3, counts as a snare: its notes take ghosts too.)
  if (v.ghosts) {
    const add: NoteIn[] = [], pitches = new Set(out.map((n) => Number(n.pitch)));
    const snare = (p: number) => [37, 38, 39, 40].includes(p) || (pitches.size === 1 && ![36, 35, 42, 44, 46, 49, 51].includes(p));
    const taken = new Set(out.map((n) => Math.round(n.at * 4)));
    for (const n of out) {
      if (!inBar(n) || !snare(Number(n.pitch)) || (n.velocity ?? 100) < 50 || rand() >= v.ghosts) continue;
      // A 16th before the hit, else after it, wherever the step is free.
      const s = Math.round(n.at * 4), to = [s - 1, s + 1].find((x) => x >= 0 && x < bars * 16 && !taken.has(x));
      if (to === undefined) continue;
      taken.add(to);
      add.push({ ...n, at: to / 4, velocity: 35, length: 0.1 });
    }
    out = [...out, ...add];
  }
  // Accents: louder on the beats, or the offbeats, or moved along by a 16th.
  // "shift" moves the accent from the loudest place in the beat to the next place that plays (8th hats: onto the
  // offbeats), and the old one gets softer.
  let accentAt = v.accents === "beats" ? 0 : v.accents === "offbeats" ? 2 : 1, softAt = -1;
  if (v.accents === "shift") {
    const sum = [0, 0, 0, 0], cnt = [0, 0, 0, 0];
    for (const n of out) if (inBar(n)) { const s = ((Math.round(n.at * 4) % 4) + 4) % 4; sum[s] += n.velocity ?? 100; cnt[s]++; }
    const used = [0, 1, 2, 3].filter((k) => cnt[k]);
    if (used.length > 1) { softAt = used.reduce((a, k) => (sum[k] / cnt[k] > sum[a] / cnt[a] ? k : a), used[0]); accentAt = used[(used.indexOf(softAt) + 1) % used.length]; }
  }
  if (v.accents) out = out.map((n) => {
    if (!inBar(n)) return n;
    const s = ((Math.round(n.at * 4) % 4) + 4) % 4;
    return { ...n, velocity: clampV((n.velocity ?? 100) * (s === accentAt ? 1.25 : s === softAt ? 0.75 : 0.85)) };
  });
  // Swing: every second 8th (and 16th) pushed late, 0.5 straight to 0.67 triplet.
  if (v.swing && v.swing !== 0.5) out = out.map((n) => {
    if (!inBar(n)) return n;
    const s = Math.round(n.at * 4);
    if (Math.abs(n.at * 4 - s) > 0.05 || s % 2 === 0) return n;
    return { ...n, at: n.at + (v.swing! - 0.5) * 0.5 };
  });
  return out.sort((a, b) => a.at - b.at);
}
