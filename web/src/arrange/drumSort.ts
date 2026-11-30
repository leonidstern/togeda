// Drum kits that sort their hits (Leo 2026-11-30, "recs" 1 and 2 on the Demucs page): what Demucs does with a
// model, read by plain DSP here. Each hit is heard in two views at once, its attack (the first 43 ms) and what
// follows (the next 43 ms), as band levels, and gets a name from where its energy sits: Kick, Snare, Hat, Open
// Hat, Tom, Cymbal or Perc, on its General MIDI key (36, 38, 42, 46…). Hits that sound alike become one pad,
// the loudest of them, each played at a velocity from its own level, so a 2-bar beat is a handful of pads, not
// one a hit. The page (main.tsx makeKit) and `togeda kit` read each piece's audio and come here (kitMake.ts).

import { fft } from "./loops";

export type DrumLabel = "kick" | "snare" | "hat" | "openhat" | "tom" | "cymbal" | "perc";
/** What a hit sounds like, as drumSort reads it. */
export type HitSound = {
  label: DrumLabel;
  /** Attack level: RMS of the first 30 ms, dB. */
  db: number;
  /** Time from the hit's peak until it is 20 dB down, ms (the slice's length when it never is). */
  decayMs: number;
  /** Shares of the attack's energy under 150 Hz, 150 Hz-6 kHz and over 6 kHz. */
  low: number; mid: number; high: number;
  /** The attack's spectral centroid, Hz. */
  centroid: number;
  /** How noisy the attack is from 150 Hz to 12 kHz: spectral flatness, 0 (a pure tone) to 1 (white noise). */
  noise: number;
  /** Band levels of the attack and of what follows, dB under the hit's loudest band (floored at -60): what "alike" compares. */
  shape: number[];
};

const N = 2048; // 43 ms at 48 kHz
const EDGES = (() => { const e: number[] = []; for (let i = 0; i <= 24; i++) e.push(40 * Math.pow(16000 / 40, i / 24)); return e; })();
const hann = (() => { const w = new Float64Array(N); for (let i = 0; i < N; i++) w[i] = 0.5 - 0.5 * Math.cos((2 * Math.PI * i) / (N - 1)); return w; })();
const FLOOR = -60;

/** One frame's power per bin (N/2), from `at` in the mono signal (zeros past its end). */
function power(mono: Float32Array, at: number): Float64Array {
  const re = new Float64Array(N), im = new Float64Array(N);
  for (let i = 0; i < N; i++) { const j = at + i; re[i] = j < mono.length ? mono[j] * hann[i] : 0; }
  fft(re, im);
  const p = new Float64Array(N / 2);
  for (let k = 0; k < N / 2; k++) p[k] = re[k] * re[k] + im[k] * im[k];
  return p;
}
function bandDb(p: Float64Array, rate: number): number[] {
  const e = new Array(24).fill(0);
  for (let k = 1; k < N / 2; k++) {
    const f = (k * rate) / N;
    if (f < EDGES[0] || f >= EDGES[24]) continue;
    let b = 0;
    while (b < 23 && f >= EDGES[b + 1]) b++;
    e[b] += p[k];
  }
  return e.map((x) => 10 * Math.log10(x + 1e-20));
}

/** A hit's sound from its audio (the slice, from just before its attack). */
export function hitSound(chs: Float32Array[], rate: number): HitSound {
  const n = chs[0]?.length ?? 0, mono = new Float32Array(n);
  for (const ch of chs) for (let i = 0; i < n; i++) mono[i] += ch[i] / chs.length;
  // Level and decay from 1 ms blocks.
  const blk = Math.max(1, Math.round(rate / 1000)), blocks: number[] = [];
  for (let i = 0; i + blk <= n || (i < n && !blocks.length); i += blk) {
    let s = 0;
    for (let j = i; j < Math.min(n, i + blk); j++) s += mono[j] * mono[j];
    blocks.push(10 * Math.log10(s / blk + 1e-20));
  }
  const first = blocks.slice(0, 30), db = 10 * Math.log10(first.reduce((a, x) => a + Math.pow(10, x / 10), 0) / Math.max(1, first.length) + 1e-20);
  let peakAt = 0;
  for (let i = 1; i < Math.min(blocks.length, 50); i++) if (blocks[i] > blocks[peakAt]) peakAt = i;
  let down = peakAt;
  while (down < blocks.length && blocks[down] > blocks[peakAt] - 20) down++;
  const decayMs = down - peakAt;
  // The two views: the attack and what follows.
  const p1 = power(mono, 0), p2 = power(mono, N);
  let lo = 0, mi = 0, hi = 0, wsum = 0, tot = 0, lg = 0, ar = 0, nb = 0;
  for (let k = 1; k < N / 2; k++) {
    const f = (k * rate) / N, x = p1[k];
    if (f < 150) lo += x; else if (f < 6000) mi += x; else hi += x;
    wsum += f * x; tot += x;
    if (f >= 150 && f < 12000) { lg += Math.log(x + 1e-20); ar += x; nb++; }
  }
  const noise = nb && ar > 0 ? Math.exp(lg / nb) / (ar / nb) : 0;
  const all = lo + mi + hi || 1, centroid = tot > 0 ? wsum / tot : 0;
  const a = bandDb(p1, rate), b = bandDb(p2, rate), top = Math.max(...a);
  const shape = [...a, ...b].map((x) => Math.max(FLOOR, Math.round((x - top) * 10) / 10));
  const s: Omit<HitSound, "label"> = { db: Math.round(db * 10) / 10, decayMs, low: lo / all, mid: mi / all, high: hi / all, centroid: Math.round(centroid), noise: Math.round(noise * 1000) / 1000, shape };
  return { label: drumLabel(s), ...s };
}

/** A hit's name from where its energy sits and how long it rings. */
export function drumLabel(s: Omit<HitSound, "label" | "shape">): DrumLabel {
  if (s.low >= 0.5 || (s.low >= 0.3 && s.centroid < 300)) return "kick";
  // Hats and cymbals are noise up high; a high tone (a bell, a blip) is a perc.
  if ((s.high >= 0.45 || (s.centroid > 5000 && s.low < 0.05)) && s.noise >= 0.05) return s.decayMs >= 400 ? "cymbal" : s.decayMs >= 120 ? "openhat" : "hat";
  if (s.centroid < 900 && s.low >= 0.08) return "tom";
  // A snare (or a clap) is a crack of noise over a short tone.
  if (s.centroid >= 900 && s.mid >= 0.4 && s.noise >= 0.05) return "snare";
  return "perc";
}

/** How alike two hits sound, 0 to 1: 1 less their shapes' mean distance in dB over 60. */
export function alikeness(x: HitSound, y: HitSound): number {
  let d = 0;
  for (let i = 0; i < x.shape.length; i++) d += Math.abs(x.shape[i] - y.shape[i]);
  return 1 - d / x.shape.length / -FLOOR;
}

/** Hits at least this alike, with the same name, are one pad (`togeda kit --alike`). */
export const ALIKE_HITS = 0.88;

/** General MIDI's keys for each name, in the order they are taken; the rest go on the first free key from 52. */
const GM: Record<DrumLabel, number[]> = {
  kick: [36, 35], snare: [38, 40, 37, 39], hat: [42, 44], openhat: [46], tom: [45, 47, 48, 50, 43, 41],
  cymbal: [49, 57, 51, 59, 55, 52], perc: [56, 54, 39, 37, 53, 58],
};
const WORD: Record<DrumLabel, string> = { kick: "Kick", snare: "Snare", hat: "Hat", openhat: "Open Hat", tom: "Tom", cymbal: "Cymbal", perc: "Perc" };
const ORDER: DrumLabel[] = ["kick", "snare", "hat", "openhat", "tom", "cymbal", "perc"];

export type SortedKit = {
  /** Each pad: the piece it plays (an index into the pieces given), its key, label and name ("Snare 2"). */
  pads: { piece: number; key: number; label: DrumLabel; name: string }[];
  /** Each piece's pad and velocity. */
  of: { pad: number; v: number }[];
};

/**
 * Pads from the pieces' sounds: with `group`, hits as alike as `alike` (and with one name) share the loudest of
 * them as their pad, each played at a velocity from its level (40 log, AUSampler's velocity curve: 127 is the
 * pad's own level); without, a pad a piece. Keys by name on General MIDI's, beyond them the first free from 52.
 */
export function sortKit(sounds: HitSound[], o: { group: boolean; alike?: number; maxKey: number }): SortedKit {
  const alike = o.alike ?? ALIKE_HITS;
  const groups: { label: DrumLabel; rep: number; members: number[] }[] = [];
  const order = sounds.map((_, i) => i).sort((a, b) => sounds[b].db - sounds[a].db || a - b);
  for (const i of order) {
    const g = o.group ? groups.find((x) => x.label === sounds[i].label && alikeness(sounds[x.rep], sounds[i]) >= alike) : undefined;
    if (g) g.members.push(i); else groups.push({ label: sounds[i].label, rep: i, members: [i] });
  }
  // Pads by name (Kick first), then each name's pads loudest first.
  groups.sort((a, b) => ORDER.indexOf(a.label) - ORDER.indexOf(b.label) || sounds[b.rep].db - sounds[a.rep].db);
  const used = new Set<number>(), count = new Map<DrumLabel, number>();
  const nextFree = () => { for (let k = 52; k <= o.maxKey; k++) if (!used.has(k)) return k; for (let k = 36; k < 52; k++) if (!used.has(k)) return k; return -1; };
  const pads: SortedKit["pads"] = [], of: SortedKit["of"] = new Array(sounds.length);
  for (const g of groups) {
    const key = GM[g.label].find((k) => !used.has(k)) ?? nextFree();
    if (key < 0) throw new Error(`That's ${groups.length} different sounds: more than a kit's keys. Make hits that sound alike one pad (a lower --alike), or fewer hits.`);
    used.add(key);
    const n = (count.get(g.label) ?? 0) + 1;
    count.set(g.label, n);
    const pad = pads.length;
    pads.push({ piece: g.rep, key, label: g.label, name: n === 1 ? WORD[g.label] : `${WORD[g.label]} ${n}` });
    for (const i of g.members) {
      const v = Math.round(127 * Math.pow(10, (sounds[i].db - sounds[g.rep].db) / 40));
      of[i] = { pad, v: Math.max(1, Math.min(127, v)) };
    }
  }
  return { pads, of };
}
