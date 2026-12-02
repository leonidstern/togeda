// The vibe read (Leo 2026-11-28, "do recs" on the vibe measures 1, 3, 5, 9, 10, 11, 12): plain DSP numbers from
// togeda-render's ear (space, character, texture, pulse) and music (key, chords, bass), turned into a song's felt
// tempo, its layers, its harmony's colour and a line of the words Omnisphere's browser uses (mood, timbre, genre).
// No learned models: thresholds, each reading with how sure it is, and the line built only from sure ones.
// The tone as the ear weighs it (hearing.ts, 2026-11-29): the spectrum's tilt and its mud and harshness as bumps over
// it, from the ear's 1/3-octave `third`, and 2-5 kHz's share of the loudness heard.
import { heardOf, tiltOf } from "./hearing";

/** What togeda-render's ear adds for the vibe (earOf). Per band arrays are [low, mids, top]. */
export type EarVibe = {
  space?: { dip: number[]; decay: number[]; sustain: number[]; attack: number[]; predelay: number[]; early: number[]; width: number[]; wet: number;
    sure: { dip: number[]; decay: number[]; attack: number[] } };
  character?: { flatness: number; centroid: number; harsh: number; density: number; voicing: number; sure: number };
  texture?: { floorDb: number; hiss: number; grit: number; sure: number };
  pulse?: [number, number][];
  /** The onset envelope's autocorrelation at 40, 41 … 200 BPM. */
  pulseCurve?: number[];
  /** The 1/3-octave spectrum against the whole (dB), 25 Hz-16 kHz. */
  third?: { hz: number[]; db: number[] };
};
type MusicLike = {
  bpm: number; bars: number; seconds: number; beatConfidence?: number; chords: string[]; key?: { fromBar: number; key: string }[];
  tempo?: { fromBar: number; bpm: number }[]; bass?: { pitch: number; at: number; length: number }[];
  ear: { bars: { on: number[]; band: number[]; level: number; db?: number[]; bright?: number[]; width?: number; pan?: number; cen?: number; dip?: number }[]; novelty?: number[] } & EarVibe & { mod?: { hz: number; strength: number; depthDb: number } };
};

/** A reading and how sure it is (0-1); `null` when it can't be read. */
export type Sure<T> = { v: T; sure: number } | null;
export type Vibe = {
  tempo: { felt: number; read: number; candidates: { bpm: number; score: number; why: string }[]; sure: number; drift: number; unsure: boolean };
  space: { decayMs: Sure<number>; predelayMs: Sure<number>; wet: Sure<number>; early: Sure<number>; width: Sure<number[]> };
  character: { attackMs: Sure<number>; sustainMs: Sure<number>; noisy: Sure<number>; centroid: Sure<number>; harsh: Sure<number>; saturation: Sure<number>;
    /** dB per octave over 500 Hz-10 kHz (pink 0), and 2-5 kHz and 200-500 Hz over that line (dB): harshness and mud as the ear hears them. */
    tilt: Sure<number>; harshDb: Sure<number>; mudDb: Sure<number>;
    /** 2-5 kHz's share of the loudness heard at a studio level (sones), and the bass lost played quietly (dB). */
    heardHarsh: Sure<number>; quietLowDb: Sure<number>;
    /** On a club system (100 dB SPL): under 160 Hz's share of the loudness heard; 25-31.5 Hz against 50-100 Hz (dB). */
    clubLow: Sure<number>; subDb: Sure<number> };
  layers: { kind: Layer; score: number }[];
  texture: { floorDb: Sure<number>; hiss: Sure<number>; grit: Sure<number>; field: Sure<number> };
  harmony: { mode: Sure<string>; drone: Sure<string>; voicing: Sure<string> };
  motion: Motion;
  story: Story | null;
  words: { mood: string[]; timbre: string[]; genre: string[] };
};
export type Layer = "kick" | "percussion" | "bass" | "pad" | "pluck" | "drone";

const median = (v: number[]) => { const s = v.filter(Number.isFinite).sort((a, b) => a - b); return s.length ? s[Math.floor(s.length / 2)] : NaN; };
const r = (x: number, d = 1) => Math.round(x * 10 ** d) / 10 ** d;
const ok = <T>(v: T, sure: number): Sure<T> => (sure > 0 ? { v, sure: r(Math.max(0, Math.min(1, sure)), 2) } : null);
const PCS = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];
const pcOf = (name: string) => PCS.indexOf(name.replace(/m$|maj7?$|7$|dim$|sus\d?$/, "").replace("Db", "C#").replace("Eb", "D#").replace("Gb", "F#").replace("Ab", "G#").replace("Bb", "A#"));
const noteName = (hz: number) => { const n = Math.round(69 + 12 * Math.log2(hz / 440)); return `${PCS[((n % 12) + 12) % 12]}${Math.floor(n / 12) - 2}`; };

/**
 * The felt tempo (rec 5): the reading's half and double and the onset envelope's own periodicities, each scored by
 * what a listener counts: hits a beat (1-4 feels like the beat), chord changes a bar (one or two), phrases of 4 or 8
 * bars from the song's novelty, and nearness to 60-110 BPM. The slower one wins a tie (a flat kick grid reads double).
 */
export function feltTempo(m: MusicLike): Vibe["tempo"] {
  const read = m.bpm, seconds = Math.max(1, m.seconds);
  const hitsPerSec = median(m.ear.bars.map((b) => b.on.reduce((a, x) => a + x, 0))) || 0;
  // Kicks (the low band's hits a second): most songs with drums have about one a beat, rarely under a half or over two.
  const lowPerSec = median(m.ear.bars.filter((b) => b.level > -60).map((b) => b.on[0])) || 0;
  const changes = m.chords.filter((c, i) => i > 0 && c !== m.chords[i - 1] && c !== "N").length;
  // music's bars are at the reading: chord changes a second.
  const chordsPerSec = changes / seconds;
  const nov = m.ear.novelty ?? [];
  const cands = new Map<number, string>();
  // The hits' periodicity as a family: a tempo with its half and double (a beat heard at 90 rings at 45 and 180 too).
  const curve = m.ear.pulseCurve ?? [], at = (b: number) => (b >= 40 && b <= 200 ? curve[Math.round(b - 40)] ?? 0 : 0);
  const fam = (b: number) => Math.max(0, at(b)) + Math.max(0, at(b / 2)) * 0.8 + Math.max(0, at(b * 2)) * 0.8;
  const famMax = Math.max(1e-6, ...Array.from({ length: 131 }, (_, i) => fam(50 + i)));
  // (A peak within 3% of the reading, its half or its double is that tempo: the curve has whole BPM only.)
  const snap = (b: number) => { for (const k of [0.5, 1, 2]) if (Math.abs(b - read * k) / (read * k) < 0.03) return r(read * k); return b; };
  for (let i = 1; i + 1 < curve.length; i++) if (curve[i] > curve[i - 1] && curve[i] >= curve[i + 1] && 40 + i >= 50 && 40 + i <= 180 && fam(40 + i) >= famMax * 0.6) cands.set(snap(40 + i), "the hits' own periodicity");
  for (const k of [0.5, 1, 2]) if (![...cands.keys()].some((c) => Math.abs(c - read * k) < 3)) cands.set(r(read * k), k === 1 ? "the beat tracker's reading" : k < 1 ? "half the reading" : "double the reading");
  const scored = [...cands].filter(([b]) => b >= 40 && b <= 200).map(([bpm, why]) => {
    const beatSec = 60 / bpm, barSec = beatSec * 4;
    const hitsBeat = hitsPerSec * beatSec, chordsBar = chordsPerSec * barSec;
    let score = 0;
    // Hits a beat: most often 8ths, two a beat (1-4 still fine).
    score += hitsBeat > 0 ? Math.max(0, 1 - Math.abs(Math.log2(hitsBeat / 2)) / 2) : 0;
    // Chords change about once a bar in most songs (a half or two at the edges).
    score += chordsBar > 0 ? 1.5 * Math.max(0, 1 - 0.8 * Math.abs(Math.log2(chordsBar))) : 0;
    // Phrases: novelty peaks every 4 or 8 bars at this tempo (bars of the reading scaled to this one's).
    if (lowPerSec > 0.3) score += 0.75 * (1 - Math.min(1, Math.abs(Math.log2((lowPerSec * beatSec) / 2)) / 2));
    if (nov.length >= 16 && read > 0) {
      const scale = read / bpm; // a bar here is `1 / scale` bars of the reading
      const step = Math.max(1, Math.round(4 / scale));
      const at = (k: number) => nov.filter((_, i) => i % step === k).reduce((a, x) => a + x, 0) / Math.max(1, Math.floor(nov.length / step));
      const best = Math.max(...Array.from({ length: step }, (_, k) => at(k))), all = nov.reduce((a, x) => a + x, 0) / nov.length;
      score += all > 0 ? Math.min(1, Math.max(0, best / all - 1)) : 0;
    }
    score += bpm >= 60 && bpm <= 110 ? 0.5 : bpm < 60 ? 0.5 * bpm / 60 : 0.5 * 110 / bpm;
    if (curve.length) score += 2 * fam(bpm) / famMax;
    return { bpm, score: r(score, 2), why };
  }).sort((a, b) => b.score - a.score || a.bpm - b.bpm);
  // No beat at all (a held pad, a short take): no tempo to feel, said as unsure rather than failing the read.
  if (!scored.length) return { felt: 0, read: r(read), candidates: [], sure: 0, drift: 0, unsure: true };
  const top = scored[0], second = scored[1];
  // A near tie goes to the slower reading (Leo hears these slower; a flat kick grid reads double). With no beat in
  // the low band (no kicks), half the tempo within 15% of the best wins: plucks and hits alone read double.
  const half = lowPerSec < 0.3 ? scored.find((c) => Math.abs(c.bpm * 2 - top.bpm) / top.bpm < 0.04 && c.score >= top.score * 0.85) : undefined;
  if (half) return { felt: Math.round(half.bpm), read: r(read), candidates: scored.slice(0, 5), sure: r(Math.min(1, (m.beatConfidence ?? 5) / 10) * 0.5, 2), drift: 0, unsure: true };
  const tie = second && top.score - second.score < 0.15 && second.bpm < top.bpm;
  const felt = tie ? second : top;
  const margin = second ? Math.abs(top.score - second.score) : 1;
  const sure = Math.min(1, (m.beatConfidence ?? 5) / 10) * Math.min(1, margin / 0.5 + 0.2);
  // Unsure: the slowest reading still close to the best (within 15%) wins: with no clear beat, people count slower.
  if (sure < 0.5) {
    const slow = scored.filter((c) => c.bpm >= 50 && c.score >= top.score * 0.85).sort((a, b) => a.bpm - b.bpm)[0];
    if (slow && slow.bpm < felt.bpm) return { felt: Math.round(slow.bpm), read: r(read), candidates: scored.slice(0, 5), sure: r(sure, 2), drift: (m.tempo ?? []).length > 1 ? r(Math.max(...m.tempo!.map((t) => t.bpm)) - Math.min(...m.tempo!.map((t) => t.bpm))) : 0, unsure: true };
  }
  const ts = (m.tempo ?? []).map((t) => t.bpm);
  const drift = ts.length > 1 ? r(Math.max(...ts) - Math.min(...ts)) : 0;
  return { felt: Math.abs(felt.bpm - read) < 0.5 ? read : Math.round(felt.bpm), read: r(read), candidates: scored.slice(0, 4), sure: r(sure, 2), drift, unsure: sure < 0.5 };
}

/** Which kinds of sound are in it (rec 9), from register and envelope: each 0-1, kept when 0.5 or more. */
export function layersOf(m: MusicLike, t: Vibe["tempo"]): Vibe["layers"] {
  const s = m.ear.space, c = m.ear.character, bars = m.ear.bars.filter((b) => b.level > -60);
  if (!s || !c || !bars.length) return [];
  const on = [0, 1, 2].map((k) => median(bars.map((b) => b.on[k])) || 0), band = [0, 1, 2].map((k) => median(bars.map((b) => b.band[k])));
  const lv = median(bars.map((b) => b.level));
  const beat = t.felt / 60;
  const clamp = (x: number) => Math.max(0, Math.min(1, x));
  const out: Vibe["layers"] = [
    // Kicks: low hits about every beat that fall far and fast.
    { kind: "kick", score: clamp((on[0] / beat) * 0.6) * clamp(s.dip[0] / 12) * (s.decay[0] > 0 && s.decay[0] < 250 ? 1 : 0.6) },
    // Percussion: top hits, sharp, noisy, falling far.
    { kind: "percussion", score: clamp(on[2] / (beat * 1.5)) * clamp(s.dip[2] / 14) * clamp(c.flatness * 40 + 0.4) },
    // Bass: a low band within 12 dB of the mids, with notes.
    { kind: "bass", score: clamp((band[0] - band[1] + 18) / 12) * clamp(on[0] / beat + 0.3) },
    // Pads: mids that hardly fall between hits (held, wet), tonal.
    { kind: "pad", score: clamp((12 - s.dip[1]) / 8) * clamp((0.05 - c.flatness) / 0.04 + 0.3) },
    // Plucks: mid or top hits that ring 60-500 ms and fall far.
    { kind: "pluck", score: clamp(Math.max(on[1], on[2]) / beat) * clamp(Math.max(s.dip[1], s.dip[2]) / 10) * (Math.max(s.decay[1], s.decay[2]) >= 60 && Math.max(s.decay[1], s.decay[2]) <= 500 ? 1 : 0.4) },
    // Drones: a low band that never falls (low dip), few low hits, steady level.
    { kind: "drone", score: clamp((8 - s.dip[0]) / 6) * clamp(1 - on[0] / beat) * clamp(lv > -40 ? 1 : 0.5) },
  ];
  return out.map((x) => ({ kind: x.kind, score: r(x.score, 2) })).filter((x) => x.score >= 0.5).sort((a, b) => b.score - a.score);
}

/** The harmony's colour (rec 11): the mode from the chords against the key, a drone or pedal note, the voicing's height. */
export function harmonyColour(m: MusicLike): Vibe["harmony"] {
  const named = m.chords.filter((c) => c && c !== "N");
  // The tonic: the first chord when it's one of the two most played (the key finder can name the relative key of
  // a modal song: D major for A Dorian), else the key's.
  const count = new Map<string, number>();
  for (const c of named) count.set(c, (count.get(c) ?? 0) + 1);
  const top2 = [...count].sort((a, b) => b[1] - a[1]).slice(0, 2).map(([c]) => c);
  const key = named.length && top2.includes(named[0]) ? named[0] : m.key?.[0]?.key ?? "", tonic = pcOf(key), minor = /m$/.test(key);
  let mode: Sure<string> = null;
  if (tonic >= 0 && named.length >= 8) {
    const rel = (c: string) => (((pcOf(c) - tonic) % 12) + 12) % 12, isMin = (c: string) => /m$/.test(c) && !/maj/.test(c);
    const has = (iv: number, min: boolean) => named.filter((c) => rel(c) === iv && isMin(c) === min).length / named.length;
    let name = minor ? "Aeolian" : "Ionian", ev = 0;
    if (minor && has(5, false) > 0.05) name = "Dorian", ev = has(5, false);            // a major IV in minor
    else if (minor && has(1, false) > 0.05) name = "Phrygian", ev = has(1, false);     // a bII
    else if (!minor && has(10, false) > 0.05) name = "Mixolydian", ev = has(10, false); // a bVII in major
    else if (!minor && has(2, false) > 0.05) name = "Lydian", ev = has(2, false);       // a major II
    else ev = 0.3;
    mode = ok(name, Math.min(1, named.length / 32) * Math.min(1, 0.5 + ev * 4) * (m.key?.length ? 1 : 0.5));
  }
  // A pedal: one bass note class under most of the song.
  let drone: Sure<string> = null;
  const bass = m.bass ?? [];
  if (bass.length >= 16) {
    const dur = new Array(12).fill(0);
    for (const n of bass) dur[((n.pitch % 12) + 12) % 12] += n.length;
    const total = dur.reduce((a, x) => a + x, 0), top = dur.indexOf(Math.max(...dur)), share = total ? dur[top] / total : 0;
    if (share >= 0.45) drone = ok(`${PCS[top]} (${Math.round(share * 100)}% of the bass)`, Math.min(1, (share - 0.35) * 3));
  }
  const c = m.ear.character;
  const voicing = c && c.voicing > 0 ? ok(`around ${noteName(c.voicing)}`, c.sure * 0.8) : null;
  return { mode, drone, voicing };
}

/**
 * Automation heard (Leo 2026-11-28, "add 6"), from the ear's bars (no extra pass over the audio): filter sweeps
 * (brightness opening or closing over 2-8 bars while the level holds), swells and fades (6 dB or more over 1-8 bars),
 * width and pan moves, throws (a bar whose tail rings 6 dB longer than the song's usual: a reverb or delay sent one
 * hit), tremolo or wobble (a repeating rise and fall inside bars: its rate in Hz) and how much moves at all (the
 * share of bars where something does: static under 10%, drift under 35%, else busy). Rates are per 16 bars.
 */
export type Motion = {
  sweeps: Sure<number>; swells: Sure<number>; fades: Sure<number>; widthMoves: Sure<number>; panMoves: Sure<number>; throws: Sure<number>;
  lfo: Sure<{ hz: number; share: number; depthDb: number }>; moving: Sure<number>; kind: "static" | "drift" | "busy" | null;
};
export function motionOf(m: MusicLike, bpm: number): Motion {
  const bars = m.ear.bars.filter((b) => b.level > -60 && b.db && b.bright);
  const n = bars.length, per16 = (k: number) => r((k / Math.max(1, n)) * 16, 2), sureN = Math.min(1, n / 32);
  if (n < 8) return { sweeps: null, swells: null, fades: null, widthMoves: null, panMoves: null, throws: null, lfo: null, moving: null, kind: null };
  // Tone per bar: its centroid on a log scale (a sweep moves it by half an octave or more), else the bright share.
  const L = bars.map((b) => b.level), B = bars.map((b) => (b.cen ? Math.log2(Math.max(50, b.cen)) * 6 : b.bright!.reduce((a, x) => a + x, 0) / 16)), W = bars.map((b) => b.width ?? 0), P = bars.map((b) => b.pan ?? 0);
  const moved = new Array(n).fill(false);
  // Runs: from bar i, the furthest bar within 8 where the change keeps one direction and reaches `need`.
  const runs = (v: number[], need: number, ok: (i: number, j: number) => boolean = () => true) => {
    let up = 0, down = 0;
    for (let i = 0; i < n - 1; ) {
      let j = i + 1, dir = Math.sign(v[j] - v[i]);
      while (j + 1 < n && j - i < 8 && Math.sign(v[j + 1] - v[j]) === dir) j++;
      if (dir && Math.abs(v[j] - v[i]) >= need && ok(i, j)) { if (dir > 0) up++; else down++; for (let k = i; k <= j; k++) moved[k] = true; i = j; } else i++;
    }
    return { up, down };
  };
  const lv = runs(L, 6), br = runs(B, 3, (i, j) => Math.abs(L[j] - L[i]) < 4);
  let wm = 0, pm = 0;
  for (let i = 2; i < n; i++) { if (Math.abs(W[i] - W[i - 2]) >= 20) wm++, moved[i] = true; if (Math.abs(P[i] - P[i - 2]) >= 15) pm++, moved[i] = true; }
  // Tremolo / wobble: the mids' level repeating at 1-12 Hz (togeda-render's mod), not the song's own hits: its rate
  // isn't the beat's, 8ths or 16ths (within 8%), unless the mids have few hits.
  const mod = m.ear.mod, beatHz = bpm / 60, midHits = median(bars.map((b) => b.on[1])) || 0;
  const onGrid = mod ? [1, 2, 4].some((k) => Math.abs(mod.hz - beatHz * k) / (beatHz * k) < 0.08) : false;
  // (A held chord beats at a few Hz too, 3-4 dB deep: a tremolo is 6 dB or more.)
  const lfoOk = !!mod && mod.strength >= 0.7 && mod.depthDb >= 6 && (!onGrid || midHits < beatHz * 0.5);
  if (lfoOk) for (let i = 0; i < n; i++) moved[i] = true;
  // Throws: a bar whose mids fall 6 dB less between hits than the song's usual (a tail filling the gaps), alone.
  // (Gaps of digital silence read 100 dB and more: 40 is "falls all the way".)
  const dips = bars.map((b) => (typeof b.dip === "number" && b.dip >= 0 ? Math.min(40, b.dip) : NaN)), md = median(dips);
  let throws = 0;
  dips.forEach((x, i) => { if (Number.isFinite(x) && Number.isFinite(md) && md - x >= 6 && !(md - (dips[i - 1] ?? md) >= 6) && !(md - (dips[i + 1] ?? md) >= 6)) throws++, moved[i] = true; });
  const share = moved.filter(Boolean).length / n;
  const lfo = lfoOk ? ok({ hz: mod!.hz, share: 1, depthDb: mod!.depthDb }, sureN * Math.min(1, mod!.strength / 0.6)) : null;
  return {
    sweeps: ok(per16(br.up + br.down), sureN), swells: ok(per16(lv.up), sureN), fades: ok(per16(lv.down), sureN),
    widthMoves: ok(per16(wm), sureN * 0.8), panMoves: ok(per16(pm), sureN * 0.8), throws: ok(per16(throws), sureN * 0.6), lfo,
    moving: ok(r(share, 2), sureN), kind: share < 0.1 ? "static" : share < 0.35 ? "drift" : "busy",
  };
}

/**
 * The story (Leo 2026-11-28, "do recs" on story 1 and 6; an independent review: in ambient and film music the story
 * lives in timbre, density and register over time): curves over 4-bar windows, each normalized to 0-1 within the
 * song: loudness, brightness, low-end weight, density (hits), width, wetness (how little the mids fall between hits)
 * and register (tone height). From them: an energy curve (loudness, density, brightness and width together), acts
 * (cut where the energy moves most), the peak's place, whether the ending resolves (quieter, darker, sparser,
 * narrower than the peak) and returns (a window like the opening's, after the middle).
 */
export type Story = { windows: number; barsPer: number; curves: Record<string, number[]>; energy: number[]; acts: { from: number; to: number; level: number }[];
  peakAt: number; resolves: Sure<string>; returns: Sure<number>; line: string; sure: number };
export function storyOf(m: MusicLike): Story | null {
  const bars = m.ear.bars;
  if (bars.length < 24) return null;
  const per = bars.length >= 96 ? 8 : 4, n = Math.floor(bars.length / per);
  const win = (f: (b: MusicLike["ear"]["bars"][number]) => number) => Array.from({ length: n }, (_, i) => { const s2 = bars.slice(i * per, (i + 1) * per).filter((b) => b.level > -70); return s2.length ? s2.reduce((a, b) => a + f(b), 0) / s2.length : NaN; });
  const lowShare = (b: MusicLike["ear"]["bars"][number]) => { const p = b.band.map((x) => 10 ** (x / 10)); return p[0] / (p[0] + p[1] + p[2] || 1); };
  const raw: Record<string, number[]> = {
    loud: win((b) => b.level), bright: win((b) => (b.bright ? b.bright.reduce((a, x) => a + x, 0) / 16 : 0)), low: win(lowShare),
    density: win((b) => b.on.reduce((a, x) => a + x, 0)), width: win((b) => b.width ?? 0), wet: win((b) => (typeof b.dip === "number" && b.dip >= 0 ? -Math.min(40, b.dip) : NaN)),
    register: win((b) => (b.cen ? Math.log2(Math.max(50, b.cen)) : NaN)),
  };
  const norm = (v: number[]) => { const f = v.filter(Number.isFinite); if (!f.length) return v.map(() => 0.5); const lo = Math.min(...f), hi = Math.max(...f); return v.map((x) => (Number.isFinite(x) ? (hi - lo > 1e-9 ? (x - lo) / (hi - lo) : 0.5) : 0.5)); };
  const curves = Object.fromEntries(Object.entries(raw).map(([k, v]) => [k, norm(v).map((x) => r(x, 2))]));
  // Energy: loudness, density and low-end weight (a bass coming in adds energy; brightness and width are a mix's
  // colour and fall when a bass enters, so they're curves of their own, not energy).
  const energy = curves.loud.map((_, i) => r((curves.loud[i] * 2 + curves.density[i] + curves.low[i]) / 4, 2));
  // Acts: cut at the biggest moves of the smoothed energy, 2-4 cuts, each act at least 2 windows.
  const sm = energy.map((_, i) => (energy[Math.max(0, i - 1)] + energy[i] + energy[Math.min(n - 1, i + 1)]) / 3);
  const moves = sm.slice(1).map((x, i) => ({ at: i + 1, d: Math.abs(x - sm[i]) })).sort((a, b) => b.d - a.d);
  const cuts: number[] = [];
  for (const mv of moves) { if (cuts.length >= Math.min(4, Math.floor(n / 3))) break; if (mv.d < 0.08) break; if (cuts.every((c) => Math.abs(c - mv.at) >= 2) && mv.at >= 2 && mv.at <= n - 2) cuts.push(mv.at); }
  cuts.sort((a, b) => a - b);
  const edges = [0, ...cuts, n], acts = edges.slice(0, -1).map((a, i) => ({ from: a * per + 1, to: edges[i + 1] * per, level: r(energy.slice(a, edges[i + 1]).reduce((x, y) => x + y, 0) / (edges[i + 1] - a), 2) }));
  // The peak: the middle of the windows within 5% of the smoothed top (a flat top is a plateau, not one window: the
  // argmax of a flat curve jumped ±30% between two renders of one project, Omnisphere's random phases moving it).
  const sm5 = energy.map((_, i) => { const w = energy.slice(Math.max(0, i - 2), i + 3); return w.reduce((a2, b2) => a2 + b2, 0) / w.length; });
  const top = Math.max(...sm5), near = sm5.map((x, i) => (x >= top * 0.92 ? i : -1)).filter((i) => i >= 0);
  const peakI = near.length ? Math.round(near.reduce((a2, b2) => a2 + b2, 0) / near.length) : energy.indexOf(Math.max(...energy)), peakAt = r((peakI + 0.5) / n, 2);
  // The ending: the last window(s) against the peak's.
  // (Both over 3 windows: one window's reading moves between renders.)
  const endI = n - 1, avg3 = (k: string, i: number) => { const w = curves[k].slice(Math.max(0, i - 1), i + 2); return w.reduce((a2, b2) => a2 + b2, 0) / w.length; };
  const pk = (k: string) => avg3(k, peakI), en = (k: string) => (curves[k][endI] + curves[k][Math.max(0, endI - 1)] + curves[k][Math.max(0, endI - 2)]) / 3;
  const ways = [["quieter", pk("loud") - en("loud")], ["darker", pk("bright") - en("bright")], ["sparser", pk("density") - en("density")], ["narrower", pk("width") - en("width")]].filter(([, d]) => (d as number) >= 0.25).map(([w]) => w as string);
  const resolves = ok(ways.length ? `thins: ${ways.join(", ")}` : "ends at full", Math.min(1, n / 8));
  // Returns: the last third's most opening-like window (all curves), against the middle's.
  const vec = (i: number) => Object.values(curves).map((c) => c[i]), dist = (a: number[], b: number[]) => Math.sqrt(a.reduce((x, v, k) => x + (v - b[k]) ** 2, 0) / a.length);
  const open = vec(0), lateBest = Math.min(...Array.from({ length: Math.max(1, Math.floor(n / 3)) }, (_, k) => dist(open, vec(n - 1 - k)))), midAvg = Array.from({ length: n }, (_, i) => i).filter((i) => i > n * 0.3 && i < n * 0.7).map((i) => dist(open, vec(i)));
  const mid = midAvg.length ? midAvg.reduce((a, b) => a + b, 0) / midAvg.length : 1;
  const returns = ok(r(Math.max(0, 1 - lateBest / Math.max(0.05, mid)), 2), Math.min(1, n / 10));
  // Layers come in: windows until density reaches 80% of its top.
  // (Full: the energy within 80% of its top; hits alone count a held chord's articulation as layers.)
  const eTop = Math.max(...energy), fullAt = energy.findIndex((x) => x >= eTop * 0.8), opening = fullAt <= 1 ? "everything in at once" : fullAt / n < 0.25 ? "a quick build" : `a slow open (full by ${Math.round((fullAt / n) * 100)}%)`;
  const line = `${opening}, ${acts.length} acts, peak at ${Math.round(peakAt * 100)}%, ${resolves?.v === "ends at full" ? "ends at full" : `a ${ways.length >= 3 ? "long " : ""}thinning end (${ways.join(", ")})`}${(returns?.v ?? 0) >= 0.5 ? ", the opening returns" : ""}`;
  return { windows: n, barsPer: per, curves, energy, acts, peakAt, resolves, returns, line, sure: r(Math.min(1, n / 10), 2) };
}

/** Two stories' shapes compared (rec 6): the gaps, in words, from the curves' shapes, not their levels. */
export function storyGaps(mine: Story, theirs: Story): string[] {
  // (a story without an energy curve, as an old or hand-made profile may keep it: nothing to compare)
  if (!mine.energy?.length || !theirs.energy?.length) return [];
  const res = (v: number[], k = 16) => Array.from({ length: k }, (_, i) => v[Math.min(v.length - 1, Math.floor((i / k) * v.length))]);
  const a = res(mine.energy), b = res(theirs.energy), mu = (v: number[]) => v.reduce((x, y) => x + y, 0) / v.length;
  const ma = mu(a), mb = mu(b), cov = a.reduce((x, v, i) => x + (v - ma) * (b[i] - mb), 0);
  const va = a.reduce((x, v) => x + (v - ma) ** 2, 0), vb = b.reduce((x, v) => x + (v - mb) ** 2, 0), sd = Math.sqrt(va * vb);
  // (two flat curves are the same shape; a flat one against one that moves is not)
  const corr = sd > 0 ? cov / sd : va === 0 && vb === 0 ? 1 : 0, out: string[] = [];
  const dp = Math.round((mine.peakAt - theirs.peakAt) * 100);
  if (Math.abs(dp) >= 15) out.push(`peak ${Math.abs(dp)}% ${dp < 0 ? "earlier" : "later"} than theirs (${Math.round(mine.peakAt * 100)}% against ${Math.round(theirs.peakAt * 100)}%)`);
  const full = (s2: Story) => { const t = Math.max(...s2.energy); return s2.energy.findIndex((x) => x >= t * 0.8) / s2.windows; };
  if (full(mine) < full(theirs) - 0.2) out.push(`layers all in by ${Math.round(full(mine) * 100)}% (theirs build to ${Math.round(full(theirs) * 100)}%)`);
  if (full(mine) > full(theirs) + 0.25) out.push(`a slower build than theirs (full at ${Math.round(full(mine) * 100)}%, theirs ${Math.round(full(theirs) * 100)}%)`);
  if ((theirs.resolves?.v ?? "").startsWith("thins") && (mine.resolves?.v ?? "") === "ends at full") out.push(`no thinning end (theirs: ${theirs.resolves!.v})`);
  if ((theirs.returns?.v ?? 0) >= 0.5 && (mine.returns?.v ?? 0) < 0.5) out.push("the opening never returns (theirs comes back near the end)");
  if (Math.abs(mine.acts.length - theirs.acts.length) >= 2) out.push(`${mine.acts.length} acts against their ${theirs.acts.length}`);
  if (corr < 0.3) out.push(`the energy's shape differs (correlation ${Math.round(corr * 100) / 100})`);
  return out;
}

/** The whole read for one song. */
export function vibeOf(m: MusicLike): Vibe {
  const tempo = feltTempo(m), s = m.ear.space, c = m.ear.character, x = m.ear.texture;
  const sd = s?.sure;
  const th = m.ear.third, tl = th ? tiltOf(th.db) : null, hd = th ? heardOf(th.db) : null, sure3 = c ? Math.max(0.6, c.sure) : 0.6;
  const space: Vibe["space"] = {
    decayMs: s && s.decay[1] > 0 ? ok(s.decay[1], sd!.decay[1]) : null,
    predelayMs: s && s.predelay[1] > 0 ? ok(s.predelay[1], sd!.dip[1] * 0.5) : null,
    wet: s && s.wet >= 0 ? ok(s.wet, sd!.dip[1]) : null,
    early: s ? ok(s.early[1], sd!.dip[1] * 0.7) : null,
    width: s ? ok(s.width, 1) : null,
  };
  const character: Vibe["character"] = {
    // No hits in the mids or the top but a sound that never falls: slow (swelling) attacks.
    attackMs: s && Math.max(sd!.attack[1], sd!.attack[2]) > 0 ? ok(Math.max(s.attack[1], s.attack[2]), Math.max(sd!.attack[1], sd!.attack[2]))
      : s && s.wet >= 0.8 && s.dip[1] >= 0 && s.dip[1] < 4 ? ok(200, 0.5) : null,
    sustainMs: s && s.sustain[1] > 0 ? ok(s.sustain[1], sd!.decay[1] * 0.8 + 0.2) : null,
    noisy: c ? ok(c.flatness, c.sure) : null,
    centroid: c ? ok(c.centroid, c.sure) : null,
    harsh: c ? ok(c.harsh, c.sure) : null,
    saturation: c ? ok(c.density, c.sure * 0.7) : null,
    // (A bump in a range that holds almost nothing the ear hears says little: its sureness falls with that share.)
    tilt: tl ? ok(tl.dbPerOct, sure3) : null, harshDb: tl && hd ? ok(tl.harshDb, sure3 * Math.min(1, hd.harsh / 0.1)) : null, mudDb: tl && hd ? ok(tl.mudDb, sure3 * Math.min(1, hd.mud / 0.1)) : null,
    heardHarsh: hd ? ok(hd.harsh, sure3) : null, quietLowDb: hd ? ok(hd.quietLowDb, sure3) : null,
    clubLow: hd ? ok(hd.clubLow, sure3) : null, subDb: hd && hd.subDb !== null ? ok(hd.subDb, sure3) : null,
  };
  // Field recording: a steady floor that's noise, not tone (high floor, flat top while quiet).
  const texture: Vibe["texture"] = {
    floorDb: x ? ok(x.floorDb, x.sure) : null, hiss: x ? ok(x.hiss, x.sure) : null, grit: x ? ok(x.grit, x.sure * 0.8) : null,
    // (hiss is the quiet moments' top band against the song's median level, dB: -60 is none, -30 a lot.)
    field: x ? ok(r(Math.max(0, Math.min(1, (x.hiss + 50) / 20)) * Math.max(0, Math.min(1, (x.floorDb + 20) / 10)), 2), x.sure * 0.6) : null,
  };
  const layers = layersOf(m, tempo), harmony = harmonyColour(m), motion = motionOf(m, m.bpm), story = storyOf(m);
  return { tempo, space, character, layers, texture, harmony, motion, story, words: wordsOf({ tempo, space, character, layers, texture, harmony, motion, story }, m) };
}

const SURE = 0.5;
/** Harsh as heard (vibe-bench): 2-5 kHz's share of the loudness and its bump over the mids' line. */
export const HARSH = { heard: 0.33, db: 6 };
const v = <T>(x: Sure<T>) => (x && x.sure >= SURE ? x.v : null);

/**
 * The vibe line (rec 12): the numbers as the words of Omnisphere's browser (its mood, timbre and genre values, as
 * `library filters Omnisphere` lists them), only from sure readings. Each word comes from one rule, so a page can say
 * why: dark from a low centroid or a minor mode, soft from slow attacks, ambient from a wet space…
 */
export function wordsOf(vb: Omit<Vibe, "words">, m: MusicLike): Vibe["words"] {
  const mood = new Set<string>(), timbre = new Set<string>(), genre = new Set<string>();
  const cen = v(vb.character.centroid), wet = v(vb.space.wet), att = v(vb.character.attackMs), mode = v(vb.harmony.mode), harsh = v(vb.character.harsh);
  const noisy = v(vb.character.noisy), drone = v(vb.harmony.drone), field = v(vb.texture.field), grit = v(vb.texture.grit), sat = v(vb.character.saturation);
  const minor = !!mode && /Aeolian|Phrygian|Dorian/.test(mode);
  const hits = median(m.ear.bars.filter((b) => b.level > -60).map((b) => b.on.reduce((a, x) => a + x, 0))) || 0;
  const beats = vb.tempo.felt / 60;
  if (cen !== null && cen < 900) mood.add("Dark"), timbre.add("Warm");
  if (cen !== null && cen > 2500) timbre.add("Bright");
  if (minor || (mode && /Aeolian|Phrygian|Dorian/.test(mode))) mood.add(cen !== null && cen < 1100 ? "Dark" : "Somber");
  if (mode === "Dorian") mood.add("Mysterious");
  if (mode === "Phrygian") mood.add("Tense");
  if (mode === "Lydian") mood.add("Dreamlike");
  if (!minor && mode && /Ionian|Mixolydian/.test(mode)) mood.add("Upbeat");
  if (wet !== null && wet >= 0.6) timbre.add("Ambient"), timbre.add("Reverberant"), genre.add("Ambient");
  if (att !== null && att >= 40) timbre.add("Soft"), timbre.add("Mellow");
  if (att !== null && att < 10 && hits / beats > 2) timbre.add("Percussive"), timbre.add("Punchy");
  // Aggressive: a third of the loudness heard at 2-5 kHz and that range 6 dB over the mids' line (a louder kick or
  // softer hats no longer change it); without the ear's spectrum, the old share.
  const harshDb = v(vb.character.harshDb), heardHarsh = v(vb.character.heardHarsh);
  if (heardHarsh !== null ? heardHarsh >= HARSH.heard && (harshDb ?? 0) >= HARSH.db : harsh !== null && harsh > 0.12) timbre.add("Aggresive");  // (sic: Omnisphere's own spelling)
  if (noisy !== null && noisy > 0.08) timbre.add("Noisy");
  if (noisy !== null && noisy < 0.02 && sat !== null && sat < 0.4) timbre.add("Pure");
  if (sat !== null && sat > 0.7) timbre.add("Distorted");
  if (drone) timbre.add("Deep"), mood.add("Meditative");
  if (field !== null && field > 0.5) timbre.add("Natural"), timbre.add("Organic"), genre.add("Experimental");
  if (vb.layers.some((l) => l.kind === "pad") && wet !== null && wet >= 0.5) genre.add("Film");
  if (hits / beats < 1.2 && vb.tempo.felt < 90) mood.add("Calm");
  if (hits / beats > 3 && vb.tempo.felt >= 110) mood.add("Energetic");
  // Motion (rec 6): the browser's words for it.
  const mo = vb.motion, mv = v(mo.moving), sw = v(mo.sweeps), lf = mo.lfo && mo.lfo.sure >= SURE ? mo.lfo.v : null, swl = v(mo.swells);
  if ((mv !== null && mv >= 0.35) || (sw !== null && sw >= 1)) timbre.add("Evolving");
  if (lf && lf.share >= 0.3) timbre.add(lf.hz >= 1 && lf.hz <= 8 ? "Pulsing" : "Wobble");
  if (sw !== null && sw >= 1) timbre.add("Sweep");
  if (swl !== null && swl >= 1) timbre.add("Swell");
  return { mood: [...mood], timbre: [...timbre], genre: [...genre] };
}

/** One line for a person ("Dark, Mysterious · Warm, Ambient, Soft · Ambient, Film"). */
export const vibeLine = (w: Vibe["words"]) => [w.mood, w.timbre, w.genre].map((x) => x.join(", ")).filter(Boolean).join(" · ") || "(nothing sure enough)";

/** The measures a taste profile keeps from the read (sure ones only; null otherwise). */
export function vibeMeasures(vb: Vibe): Record<string, number | null> {
  const n = (x: Sure<number>) => (x && x.sure >= SURE ? r(x.v, 3) : null);
  const w = vb.space.width && vb.space.width.sure >= SURE ? vb.space.width.v : null;
  return {
    feltBpm: vb.tempo.sure >= 0.3 ? vb.tempo.felt : null,
    decayMs: n(vb.space.decayMs), predelayMs: n(vb.space.predelayMs), wet: n(vb.space.wet), earlyDb: n(vb.space.early),
    widthLow: w ? w[0] : null, widthMid: w ? w[1] : null, widthHigh: w ? w[2] : null,
    attackMs: n(vb.character.attackMs), sustainMs: n(vb.character.sustainMs), noisy: n(vb.character.noisy), centroidHz: n(vb.character.centroid),
    harsh: n(vb.character.harsh), tilt: n(vb.character.tilt), harshDb: n(vb.character.harshDb), mudDb: n(vb.character.mudDb), heardHarsh: n(vb.character.heardHarsh), quietLowDb: n(vb.character.quietLowDb), clubLow: n(vb.character.clubLow), subDb: n(vb.character.subDb), saturation: n(vb.character.saturation), floorDb: n(vb.texture.floorDb), hiss: n(vb.texture.hiss), grit: n(vb.texture.grit),
    sweeps: n(vb.motion.sweeps), swells: n(vb.motion.swells), fades: n(vb.motion.fades), widthMoves: n(vb.motion.widthMoves), panMoves: n(vb.motion.panMoves),
    throws: n(vb.motion.throws), lfoHz: vb.motion.lfo && vb.motion.lfo.sure >= SURE ? vb.motion.lfo.v.hz : null, moving: n(vb.motion.moving),
  };
}
