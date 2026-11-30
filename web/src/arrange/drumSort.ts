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
  /** Attack level: RMS of the first 30 ms less what rang before it (a hit on a loud ring isn't louder for it), dB. */
  db: number;
  /**
   * Time from the hit's peak until it is 20 dB down (or down to what already rang before it), ms; when the slice
   * ends first (a ride cut at the next hit), how long its fall from 20 to 60 ms after the peak to the slice's end
   * would take to reach 20 dB down.
   */
  decayMs: number;
  /** As decayMs, but down 20 dB whatever rang before it. */
  ringMs: number;
  /** Shares of the attack's energy under 150 Hz, 150 Hz-6 kHz and over 6 kHz. */
  low: number; mid: number; high: number;
  /** The share under 150 Hz of the attack and the body after it (a kick's weight is in its body, a hat's crack up front). */
  lowAll: number;
  /** Where the energy under 300 Hz peaks (attack and body), Hz. */
  lowHz: number;
  /** The low end's pitch fall: its mean frequency under 300 Hz in the attack over that in the body (a kick's sweep falls far, a tom rings at its pitch). */
  sweep: number;
  /** Where the hit starts in its slice, frames: alike hits sharing a pad are played this much apart. */
  attack: number;
  /** The slice's length, frames. */
  frames: number;
  /** The first 60 ms's level line (rectified, 0.25 ms mean): shared pads line up on it. */
  env: Float32Array;
  /** The attack's spectral centroid, Hz. */
  centroid: number;
  /** How noisy the attack is, from 150 Hz to 12 kHz or from 4 to 16 kHz, whichever is noisier: spectral flatness, 0 (a pure tone) to 1 (white noise). */
  noise: number;
  /** Of the energy under 300 Hz (attack and body), the share under 90 Hz: a kick's, where a tom sits higher. */
  sub: number;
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

/**
 * A hit's sound from its audio (the slice, from just before its attack). With `before` (the audio just before
 * the slice, any length; its last 43 ms are read), what was already sounding is taken out of the attack, as
 * Demucs hears a hit apart from the chord or the ring under it: only what the hit adds is named and compared.
 */
export function hitSound(chs: Float32Array[], rate: number, before?: Float32Array[]): HitSound {
  const n = chs[0]?.length ?? 0, mono = new Float32Array(n);
  for (const ch of chs) for (let i = 0; i < n; i++) mono[i] += ch[i] / chs.length;
  let under: Float64Array | null = null;
  const bn = before?.[0]?.length ?? 0;
  if (before && bn >= N / 4) {
    const bm = new Float32Array(N), off = N - Math.min(N, bn);
    for (const ch of before) for (let i = 0; i < Math.min(N, bn); i++) bm[off + i] += ch[bn - Math.min(N, bn) + i] / before.length;
    under = power(bm, 0);
  }
  // Level from 1 ms blocks.
  const blk = Math.max(1, Math.round(rate / 1000)), blocks: number[] = [];
  for (let i = 0; i + blk <= n || (i < n && !blocks.length); i += blk) {
    let s = 0;
    for (let j = i; j < Math.min(n, i + blk); j++) s += mono[j] * mono[j];
    blocks.push(10 * Math.log10(s / blk + 1e-20));
  }
  const first = blocks.slice(0, 30), db = 10 * Math.log10(first.reduce((a, x) => a + Math.pow(10, x / 10), 0) / Math.max(1, first.length) + 1e-20);
  let peakAt = 0;
  for (let i = 1; i < Math.min(blocks.length, 50); i++) if (blocks[i] > blocks[peakAt]) peakAt = i;
  // Decay on 10 ms means (noise dips one block deep don't end it), down 20 dB or to what rang before the hit.
  const mean = (a: number, b: number) => { const x = blocks.slice(Math.max(0, a), Math.max(a + 1, Math.min(blocks.length, b))); return 10 * Math.log10(x.reduce((s, v) => s + Math.pow(10, v / 10), 0) / Math.max(1, x.length) + 1e-20); };
  let beforeDb = -200;
  if (before && bn >= blk * 10) {
    let e = 0;
    const m = Math.min(bn, blk * 20);
    for (const ch of before) for (let i = bn - m; i < bn; i++) e += (ch[i] * ch[i]) / before.length;
    beforeDb = 10 * Math.log10(e / m + 1e-20);
  }
  const loudest = mean(peakAt, peakAt + 10);
  const decayTo = (target: number) => {
    for (let i = peakAt; i + 10 <= blocks.length; i += 2) if (mean(i, i + 10) <= target) return i - peakAt;
    // Cut before it fell that far: from its fall to the slice's last 40 ms, from 20 ms after the peak, or in a slice
    // of 300 ms or more from 100 ms (a ride's stick ping falls fast, its wash slowly: the slice check of 2026-11-30
    // heard rides cut at the next hit, 436 ms on, called Open Hat).
    const endAt = blocks.length - 4, e0 = endAt - peakAt >= 300 ? peakAt + 100 : peakAt + 20;
    const early = mean(e0, e0 + 40), late = mean(endAt - 40, endAt), dt = endAt - 20 - (e0 + 20);
    const cut = blocks.length - peakAt;
    if (dt >= 60 && early > late) return Math.max(cut, Math.round(e0 + 20 - peakAt + (20 - (loudest - early)) / ((early - late) / dt)));
    return dt >= 60 ? Math.max(cut, 2000) : cut;
  };
  // Down to what rang before it (a closed hat on an open hat's ring is short), and as it rings whatever is under it
  // (a tom on the ring of the one before still rings).
  const decayMs = decayTo(Math.max(loudest - 20, beforeDb + 3)), ringMs = beforeDb + 3 > loudest - 20 ? decayTo(loudest - 20) : decayMs;
  // Where the hit starts: its first sample a quarter of the way to its loudest in the first 50 ms.
  let amax = 0, attack = 0;
  for (let i = 0; i < Math.min(n, blk * 50); i++) amax = Math.max(amax, Math.abs(mono[i]));
  while (attack < n && Math.abs(mono[attack]) < amax / 4) attack++;
  const sm = Math.max(1, Math.round(rate / 4000)), env = new Float32Array(Math.min(n, Math.round(rate * 0.06)));
  for (let i = 0, acc = 0; i < env.length; i++) { acc += Math.abs(mono[i]) - (i >= sm ? Math.abs(mono[i - sm]) : 0); env[i] = acc / sm; }
  // The two views: the attack and what follows.
  const raw = power(mono, 0), p1 = Float64Array.from(raw), p2 = power(mono, N);
  if (under) for (let k = 0; k < N / 2; k++) { p1[k] = Math.max(p1[k] * 0.01, p1[k] - under[k]); p2[k] = Math.max(p2[k] * 0.01, p2[k] - under[k]); }
  let lo = 0, mi = 0, hi = 0, wsum = 0, tot = 0, lg = 0, ar = 0, nb = 0, s90 = 0, s300 = 0, lgh = 0, arh = 0, nbh = 0, la = 0, aa = 0, lowTop = 0, lowHz = 0, f1 = 0, e1 = 0, f2 = 0, e2 = 0;
  for (let k = 1; k < N / 2; k++) {
    const f = (k * rate) / N, x = p1[k];
    // The low end's weight from the attack and the body after it (a kick's sweep starts high and falls).
    if (f < 90) s90 += x + p2[k];
    if (f < 300) { s300 += x + p2[k]; if (x + p2[k] > lowTop) { lowTop = x + p2[k]; lowHz = f; } f1 += f * x; e1 += x; f2 += f * p2[k]; e2 += p2[k]; }
    if (f < 150) la += x + p2[k];
    aa += x + p2[k];
    if (f < 150) lo += x; else if (f < 6000) mi += x; else hi += x;
    wsum += f * x; tot += x;
    // Noisiness from the attack as heard (a subtracted spectrum's holes would read as tone).
    if (f >= 150 && f < 12000) { lg += Math.log(raw[k] + 1e-20); ar += raw[k]; nb++; }
    // And up high on its own, where a chord under a hat has nothing.
    if (f >= 4000 && f < 16000) { lgh += Math.log(raw[k] + 1e-20); arh += raw[k]; nbh++; }
  }
  const flat = (l: number, a: number, n: number) => (n && a > 0 ? Math.exp(l / n) / (a / n) : 0);
  const noise = Math.max(flat(lg, ar, nb), flat(lgh, arh, nbh));
  const all = lo + mi + hi || 1, centroid = tot > 0 ? wsum / tot : 0;
  const a = bandDb(p1, rate), b = bandDb(p2, rate), top = Math.max(...a);
  const shape = [...a, ...b].map((x) => Math.max(FLOOR, Math.round((x - top) * 10) / 10));
  const s: Omit<HitSound, "label"> = { db: Math.round((beforeDb > -200 ? Math.max(db - 12, 10 * Math.log10(Math.max(1e-20, Math.pow(10, db / 10) - Math.pow(10, beforeDb / 10)))) : db) * 10) / 10, decayMs, ringMs, low: lo / all, mid: mi / all, high: hi / all, centroid: Math.round(centroid), noise: Math.round(noise * 1000) / 1000, sub: s300 > 0 ? Math.round((s90 / s300) * 1000) / 1000 : 0, lowAll: aa > 0 ? Math.round((la / aa) * 1000) / 1000 : 0, lowHz: Math.round(lowHz), sweep: e1 > 0 && e2 > 0 && f2 > 0 ? Math.round((f1 / e1 / (f2 / e2)) * 100) / 100 : 1, attack, frames: n, env, shape };
  return { label: drumLabel(s), ...s };
}

/** The audio just before frame `a` that hitSound's `before` reads: 43 ms of each channel. */
export const beforeOf = (src: Float32Array[], a: number): Float32Array[] => src.map((ch) => ch.slice(Math.max(0, a - N), Math.max(0, a)));

/** A hit's name from where its energy sits and how long it rings. */
export function drumLabel(s: Omit<HitSound, "label" | "shape" | "attack" | "frames" | "env">): DrumLabel {
  // Low and deep is a kick, its attack and body together (a hat on top of it is loud only in the first few ms); a
  // floor tom sits over 90 Hz and rings at its pitch. The slice check of 2026-11-30 heard house kicks (80-96% of
  // them under 150 Hz) called Tom by their share under 90 Hz alone: a kick's pitch falls (its sweep), so a hit over
  // 90 Hz is a tom only when its pitch holds and it rings (the third check: 90 ms house kicks with no fall to see
  // were still Tom).
  const low = Math.max(s.low, s.lowAll);
  if (low >= 0.5 || (low >= 0.3 && s.centroid < 300)) return s.sub < 0.2 && s.sweep < 1.3 && s.ringMs >= 150 ? "tom" : "kick";
  // Hats and cymbals are noise up high; a high tone (a bell, a blip) is a perc.
  if ((s.high >= 0.45 || (s.centroid > 5000 && s.low < 0.05)) && s.noise >= 0.05) return s.decayMs >= 450 ? "cymbal" : s.decayMs >= 120 ? "openhat" : "hat";
  if (s.centroid < 900 && (s.low >= 0.08 || s.lowHz >= 120)) return "tom";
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
/**
 * Hats and cymbals are noise, so two strokes always look a little apart, and one played for another rarely nulls:
 * they share a pad only a little more alike than drums with a tone (the slice check of 2026-11-30 heard 53 hats
 * on 3 pads, 5 of them 3 dB off), and, when one rings past 120 ms, only when they ring about as long.
 */
const ALIKE_NOISE = 0.03;
const NOISY: ReadonlySet<DrumLabel> = new Set(["hat", "openhat", "cymbal"]);

/** How much longer than its pad (frames) a hit's slice may be, 20 ms: the pad's tail is mostly quiet by then. */
const SLACK = 960;
/** A Tom or Perc this alike a Kick, thumping at its pitch (the same 23 Hz bin) or as alike as alike hits with some sub under 90 Hz (the fifth check's ghost kick under a hat), is a Kick (a kick on the ring of the one before can read as higher; the bands alone hear a 110 Hz tom as 0.92 alike a kick). */
const KICK_LIKE = 0.8;

/**
 * Where hit `h` sits in its slice against pad `r`'s hit in its own, frames: the lag that best lines up their level
 * lines over the pad's first 10 ms (from 1 ms before its attack), within 10 ms of where their attacks say (the fifth check heard hits at the 5 ms edge). A level
 * line, not the waveform: two strokes of a hat are different noise. The third check heard notes moved by the
 * attacks alone still up to 5 ms off in dense loops, where a hit starts on the ring of the one before.
 */
function lineUp(r: HitSound, h: HitSound): number {
  const near = h.attack - r.attack, a = Math.max(0, r.attack - 48), b = Math.min(r.env.length, r.attack + 480), w = b - a;
  if (w < 48) return near;
  // Pearson's correlation: what rang under either hit (a level floor) doesn't pull the match.
  let rm = 0;
  for (let k = a; k < b; k++) rm += r.env[k] / w;
  let rr = 0;
  for (let k = a; k < b; k++) rr += (r.env[k] - rm) ** 2;
  const at = (j: number) => (j >= 0 && j < h.env.length ? h.env[j] : 0);
  let best = near, top = -2;
  for (let d = near - 480; d <= near + 480; d++) {
    let hm = 0;
    for (let k = a; k < b; k++) hm += at(k + d) / w;
    let xy = 0, hh = 0;
    for (let k = a; k < b; k++) { const y = at(k + d) - hm; xy += (r.env[k] - rm) * y; hh += y * y; }
    const c = hh > 0 && rr > 0 ? xy / Math.sqrt(rr * hh) : -2;
    if (c > top + 1e-9) { top = c; best = d; }
  }
  return Math.max(-960, Math.min(960, best));
}

/**
 * General MIDI's keys for each name, in the order they are taken. A name's further pads ("Kick 3") and every Perc
 * (no General MIDI key means "some other hit") go from key 84 up, past General MIDI's drums, so none lands on a
 * key that names another sound (the slice check heard Kick 3 on 52, Chinese Cymbal).
 */
const GM: Record<DrumLabel, number[]> = {
  kick: [36, 35], snare: [38, 40], hat: [42, 44], openhat: [46], tom: [45, 47, 48, 50, 43, 41],
  cymbal: [49, 57, 51, 59, 55, 52], perc: [],
};
/** The first key past General MIDI's drums. */
export const KIT_MORE_KEY = 84;
const WORD: Record<DrumLabel, string> = { kick: "Kick", snare: "Snare", hat: "Hat", openhat: "Open Hat", tom: "Tom", cymbal: "Cymbal", perc: "Perc" };
const ORDER: DrumLabel[] = ["kick", "snare", "hat", "openhat", "tom", "cymbal", "perc"];

export type SortedKit = {
  /** Each pad: the piece it plays (an index into the pieces given), its key, label and name ("Snare 2"). */
  pads: { piece: number; key: number; label: DrumLabel; name: string }[];
  /** Each piece's pad, velocity, and how many frames after its piece's start the pad plays so its hit lands where the piece's did. */
  of: { pad: number; v: number; lag: number }[];
};

/**
 * Pads from the pieces' sounds: with `group`, hits as alike as `alike` (and with one name) share the loudest of
 * them as their pad, each played at a velocity from its level (40 log, AUSampler's velocity curve: 127 is the
 * pad's own level); without, a pad a piece. Keys by name on General MIDI's, beyond them the first free from KIT_MORE_KEY.
 */
export function sortKit(sounds: HitSound[], o: { group: boolean; alike?: number; maxKey: number }): SortedKit {
  const alike = o.alike ?? ALIKE_HITS;
  const groups: { label: DrumLabel; rep: number; members: number[] }[] = [];
  const order = sounds.map((_, i) => i).sort((a, b) => sounds[b].db - sounds[a].db || a - b);
  // A low hit that sounds like one of the loop's kicks is a kick (the slice checks heard 4/4 kicks cut by the next
  // hit called Tom and Perc while sounding like the Kick pad).
  const kicks = sounds.filter((x) => x.label === "kick");
  const label = sounds.map((h) => (h.label === "tom" || h.label === "perc") && kicks.some((k) => alikeness(k, h) >= KICK_LIKE && (Math.abs(k.lowHz - h.lowHz) <= 12 || (alikeness(k, h) >= ALIKE_HITS && h.sub >= 0.1))) ? "kick" : h.label);
  for (const i of order) {
    const fits = (x: { label: DrumLabel; rep: number }) => {
      const r = sounds[x.rep], h = sounds[i];
      if (x.label !== label[i]) return false;
      if (!NOISY.has(h.label)) return alikeness(r, h) >= alike;
      const long = Math.max(r.decayMs, h.decayMs);
      return alikeness(r, h) >= Math.min(1, alike + ALIKE_NOISE) && (long < 120 || long <= 1.5 * Math.min(r.decayMs, h.decayMs));
    };
    // A pad plays only as long as its own slice: a note in a longer slot would go quiet at the pad's end (the third
    // check heard gaps where a 0.23 s kick stood in for 0.44 s ones), so a hit with a slot over 20 ms longer than the
    // pad (the loudest) gets its own.
    const g = o.group ? groups.find((x) => fits(x) && sounds[i].frames <= sounds[x.rep].frames + SLACK) : undefined;
    if (g) g.members.push(i); else groups.push({ label: label[i], rep: i, members: [i] });
  }
  // Pads by name (Kick first), then each name's pads loudest first.
  groups.sort((a, b) => ORDER.indexOf(a.label) - ORDER.indexOf(b.label) || sounds[b.rep].db - sounds[a.rep].db);
  const used = new Set<number>(), count = new Map<DrumLabel, number>();
  const nextFree = () => { for (let k = KIT_MORE_KEY; k <= o.maxKey; k++) if (!used.has(k)) return k; for (let k = 36; k < KIT_MORE_KEY; k++) if (!used.has(k)) return k; return -1; };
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
      // The pad's hit sits `attack` into its own slice; this piece's hit sat its own way in (the slice check heard
      // shared pads 3-5 ms off): the note moves by the difference, lined up on their level lines.
      const lag = i === g.rep ? 0 : lineUp(sounds[g.rep], sounds[i]);
      of[i] = { pad, v: Math.max(1, Math.min(127, v)), lag };
    }
  }
  return { pads, of };
}
