// Rules: Togeda's own electronic patterns (drums by genre with fill, build, drop and break; basslines;
// chords, stabs and arps in the key). Written here, no data, no licence to track.
import { CH, CLAP, CRASH, K, OH, RIDE, RIM, S, TH, TL, TM, type Key, type NoteIn, type Pattern } from "./common";
import { bassPitch, snapToChord, voicing } from "./score";


type Grid = { [pitch: number]: string };  // 16 steps a bar: "x" hit, "a" accent, "g" ghost, "." rest
export const DRUMS: Record<string, { bpm: number; swing?: number; grid: Grid; tags: string[] }> = {
  house: { bpm: 124, grid: { [K]: "x...x...x...x...", [CLAP]: "....x.......x...", [OH]: "..x...x...x...x.", [CH]: "g.g.g.g.g.g.g.g." }, tags: ["four on the floor", "deep house", "tech house"] },
  techno: { bpm: 130, grid: { [K]: "x...x...x...x...", [RIM]: "....x.......x...", [OH]: "..x...x...x...x.", [RIDE]: "gggggggggggggggg" }, tags: ["four on the floor", "minimal", "peak time"] },
  trance: { bpm: 138, grid: { [K]: "x...x...x...x...", [CLAP]: "....x.......x...", [OH]: "..a...a...a...a.", [CH]: "x.x.x.x.x.x.x.x." }, tags: ["four on the floor", "uplifting", "psy"] },
  garage: { bpm: 132, swing: 0.6, grid: { [K]: "x.........x.....", [S]: "....x.......x...", [CH]: "x.xgx.xgx.xgx.xg", [RIM]: ".......g......g." }, tags: ["2-step", "uk garage", "shuffle"] },
  breakbeat: { bpm: 130, grid: { [K]: "x.........x.....", [S]: "....x..g.g..x...", [CH]: "x.x.x.x.x.x.x.x." }, tags: ["breaks", "big beat"] },
  dnb: { bpm: 174, grid: { [K]: "x.........x.....", [S]: "....x.......x...", [CH]: "x.x.x.x.x.x.x.x.", [OH]: ".............a.." }, tags: ["drum and bass", "jungle", "liquid"] },
  dubstep: { bpm: 140, grid: { [K]: "x.....x.........", [S]: "........x.......", [CH]: "x.x.x.x.x.x.x.x." }, tags: ["half time", "bass music"] },
  trap: { bpm: 140, grid: { [K]: "x......x..x.....", [CLAP]: "........x.......", [CH]: "xxxxxxxxxxxxxxxx" }, tags: ["half time", "808", "hat rolls"] },
  electro: { bpm: 125, grid: { [K]: "x..x..x...x.....", [CLAP]: "....x.......x...", [CH]: "x.x.x.x.x.x.x.x." }, tags: ["electro", "808"] },
};
const BASS: Record<string, { desc: string; tags: string[] }> = {
  offbeat: { desc: "the root on every 8th off the beat", tags: ["house", "trance"] },
  rolling: { desc: "16ths on the root, the octave off the beat", tags: ["techno", "psy", "rolling"] },
  acid: { desc: "a 16th line with accents and slides, 303 style", tags: ["acid", "techno"] },
  sub: { desc: "a held root a bar", tags: ["dnb", "dubstep", "trap", "808"] },
  reese: { desc: "long notes, two a bar", tags: ["dnb", "reese"] },
};
const KEYS: Record<string, { desc: string; tags: string[] }> = {
  pads: { desc: "a chord held each bar", tags: ["pad", "chords"] },
  stabs: { desc: "short chords off the beat", tags: ["stab", "house", "garage"] },
  "arp-up": { desc: "16th arpeggio up the chord", tags: ["arp", "trance"] },
  "arp-updown": { desc: "16th arpeggio up and down", tags: ["arp"] },
  gate: { desc: "a 16th trance gate on the chord", tags: ["gate", "trance"] },
};

export function rulePatterns(): Pattern[] {
  const out: Pattern[] = [];
  for (const [style, d] of Object.entries(DRUMS))
    for (const v of ["", "fill", "build", "drop", "break"]) out.push({ name: v ? `${style}-${v}` : style, source: "rules", kind: "drums", style, bpm: d.bpm, bars: v === "build" ? 4 : 1, fill: v === "fill", tags: [...d.tags, ...(v ? [v] : [])] });
  for (const [k, b] of Object.entries(BASS)) out.push({ name: `bass-${k}`, source: "rules", kind: "bass", style: k, bpm: 0, bars: 1, tags: [b.desc, ...b.tags] });
  for (const [k, b] of Object.entries(KEYS)) out.push({ name: k, source: "rules", kind: k.startsWith("arp") || k === "gate" ? "arp" : "chords", style: k, bpm: 0, bars: 1, tags: [b.desc, ...b.tags] });
  // Pitched generators (pitched.ts).
  out.push({ name: "bass-on-kick", source: "rules", kind: "bass", style: "lock", bpm: 0, bars: 4, tags: ["the root on every kick of the Drums track (or --with <genre>)", "house", "techno"] });
  out.push({ name: "bass-in-gaps", source: "rules", kind: "bass", style: "lock", bpm: 0, bars: 4, tags: ["the root in the 8ths the kick leaves free", "offbeat", "rolling"] });
  out.push({ name: "arp-euclid", source: "rules", kind: "arp", style: "euclidean", bpm: 0, bars: 4, tags: ["a Euclidean arp on chord tones (--hits 5 --rotate 0)", "arp"] });
  out.push({ name: "melody", source: "rules", kind: "chords", style: "motif", bpm: 0, bars: 4, tags: ["a tune grown from a 1-bar motif: again, a step up, upside down, an answer home (--seed)", "melody", "lead"] });
  out.push({ name: "algo", source: "rules", kind: "drums", style: "algorithmic", bpm: 0, bars: 4, tags: ["euclidean", "additive", "every n", "deep", "complement", "cellular automata", "turing machine", "probability grid", "markov", "--kick e4 --snare e2+4 --hats n2"] });
  return out;
}

const PROG = { minor: [[0, 3, 7], [8, 12, 15], [3, 7, 10], [10, 14, 17]], major: [[0, 4, 7], [7, 11, 14], [9, 12, 16], [5, 9, 12]] };
/** The 4-bar progression the pitched rules follow (minor: i VI III VII; major: I V vi IV), as semitones over the key's root. */
export const progression = (key: Key) => (key.minor ? PROG.minor : PROG.major);

/** Notes for `bars` bars of a rule pattern (drums at their GM notes; pitched parts in the key, chords from its 4-bar progression, or the plan's chords). */
export function ruleNotes(name: string, bars: number, key: Key): NoteIn[] {
  const n: NoteIn[] = [];
  const hit = (p: number, at: number, v: number, len = 0.25) => n.push({ pitch: p, at, length: len, velocity: Math.max(1, Math.min(127, Math.round(v))) });
  const [style, variant] = name.split(/-(fill|build|drop|break)$/);
  const d = DRUMS[style];
  if (d) {
    const hats = (p: number) => p === CH || p === OH || p === RIDE;
    for (let b = 0; b < bars; b++) {
      const last = b === bars - 1;
      // A build (Leo 2026-11-28, "fix": take 5's build had 130 notes and its drop 19): it climbs. Layers come in
      // bar by bar, everything gets louder, the hats go from quarters to the full row and back to quarters in
      // the last bar (room for the roll), the kick breathes for the last half bar, and the drop lands on it.
      const p = variant === "build" ? (bars > 1 ? b / (bars - 1) : 1) : 0;
      for (const [pp, row] of Object.entries(d.grid)) {
        const pitch = Number(pp);
        if (variant === "break" && (pitch === K)) continue;
        for (let s = 0; s < 16; s++) {
          const c = row[s];
          if (c === ".") continue;
          if (variant === "fill" && last && s >= 12 && pitch !== K) continue;
          if (variant === "build") {
            if (pitch === K && last && s >= 8 && bars > 1) continue;
            if (hats(pitch) && (p < 0.34 || (last && bars > 1)) && s % 4 !== 0) continue;
            if (hats(pitch) && p < 0.67 && s % 2) continue;
            if (!hats(pitch) && pitch !== K && last) continue;  // the snare roll has the last bar
          }
          const swing = d.swing && s % 2 ? (d.swing - 0.5) * 0.5 : 0;
          const v = c === "a" ? 115 : c === "g" ? 60 : 95;
          hit(pitch, b * 4 + s / 4 + swing, variant === "build" ? v * (0.72 + 0.28 * p) : variant === "drop" ? Math.min(127, v * 1.08) : v);
        }
      }
      // Trap's hat rolls: 32nds then triplets in the last beat of every other bar.
      if (style === "trap" && b % 2 === 1 && variant !== "build") for (let k = 0; k < 6; k++) hit(CH, b * 4 + 3 + k / 6, 70 + k * 6, 1 / 6);
      if (variant === "fill" && last) {
        const toms = [TH, TH, TM, TM, TL, TL, S, S];
        for (let k = 0; k < 8; k++) hit(toms[k], b * 4 + 3 + k / 8 - 0.0, 80 + k * 5, 0.125);
      }
    }
    // A build's snare roll: quarters, 8ths, 16ths, and 32nds only in its very last beat, from soft to loud.
    if (variant === "build") {
      const total = bars * 4;
      for (let b = 0; b < bars; b++) {
        const per = [1, 2, 4, 4][bars > 1 ? Math.min(3, Math.round((b / (bars - 1)) * 3)) : 3];
        for (let k = 0; k < 4 * per; k++) {
          const at = b * 4 + k / per, last = b === bars - 1 && at >= total - 1;
          if (last) { for (let j = 0; j < 2; j++) hit(S, at + j / 8, 64 + ((at + j / 8) / total) * 58, 1 / 8); continue; }
          hit(S, at, 60 + (at / total) * 55, 1 / per);
        }
      }
    }
    // A drop: the fullest bar there is. A crash on its one, the kick on beat 3 too, a clap on the snare, open hats
    // off the beat, 16th hats.
    if (variant === "drop") {
      hit(CRASH, 0, 120, 2);
      for (let b = 0; b < bars; b++) {
        const at = (s: number) => n.some((x) => Math.abs(Number(x.at) - (b * 4 + s / 4)) < 0.1 && x.pitch === K);
        if (!at(8)) hit(K, b * 4 + 2, 112);
        if (d.grid[S] && !d.grid[CLAP]) for (let s = 0; s < 16; s++) if (d.grid[S][s] !== "." && d.grid[S][s] !== "g") hit(CLAP, b * 4 + s / 4, 100);
        if (!d.grid[OH]) for (const s of [2, 6, 10, 14]) hit(OH, b * 4 + s / 4, 88, 0.2);
        const ch = d.grid[CH] ?? "";
        for (let s = 0; s < 16; s++) if (!ch[s] || ch[s] === ".") hit(CH, b * 4 + s / 4, 58, 0.12);
      }
    }
    return n.sort((x, y) => x.at - y.at);
  }
  const prog = progression(key), base = 36 + key.root;  // bass from C2
  const chordAt = (b: number) => prog[b % 4];
  // The plan's chord at a bar (Leo 2026-11-28, "fix"): voiced with its 7ths, 9ths and sus, each led to the nearest
  // inversion from the one before; without a plan, the key's 4-bar progression in root position as before.
  const harm = (b: number) => key.chordAt?.(b) ?? null;
  let prev: number[] | undefined;
  const voiced = (b: number, max = 4, center = 62) => {
    const h = harm(b);
    if (!h) return chordAt(b).map((x) => 60 + key.root + x - (key.root > 6 ? 12 : 0));
    return (prev = voicing(h, { max, center, prev }));
  };
  if (name.startsWith("bass-")) {
    const kind = name.slice(5);
    for (let b = 0; b < bars; b++) {
      const h = harm(b), r = h ? bassPitch(h) : base + chordAt(b)[0];
      const iv = (x: number) => (h ? snapToChord(x, h) : x);
      if (kind === "offbeat") for (let q = 0; q < 4; q++) hit(r, b * 4 + q + 0.5, 100, 0.4);
      else if (kind === "rolling") for (let s = 0; s < 16; s++) { if (s % 4 === 0) continue; hit(r + (s % 2 ? 12 : 0), b * 4 + s / 4, s % 2 ? 85 : 100, 0.2); }
      else if (kind === "acid") { const line = [0, 0, 12, 0, 3, 0, 15, 7, 0, 10, 0, 12, 5, 0, 3, 12]; for (let s = 0; s < 16; s++) { if (s % 3 === 2 && s !== 14) continue; hit(r + iv(line[s]), b * 4 + s / 4, s % 4 === 0 || line[s] >= 12 ? 120 : 80, s % 5 === 0 ? 0.45 : 0.2); } }
      else if (kind === "sub") hit(r, b * 4, 110, 3.9);
      else if (kind === "reese") { hit(r, b * 4, 100, 1.9); hit(r + (b % 2 ? iv(3) : 0), b * 4 + 2, 100, 1.9); }
      else throw new Error(`no bass pattern ${kind}`);
    }
    return n;
  }
  for (let b = 0; b < bars; b++) {
    if (name === "pads") { for (const p of voiced(b, 5, 60)) hit(p, b * 4, 80, 3.95); }
    else if (name === "stabs") { const ch = voiced(b); for (let q = 0; q < 4; q++) for (const p of ch) hit(p, b * 4 + q + 0.5, 100, 0.2); }
    else if (name === "gate") { const ch = voiced(b); for (let s = 0; s < 16; s++) { if (s % 4 === 3) continue; for (const p of ch) hit(p, b * 4 + s / 4, s % 4 === 0 ? 105 : 85, 0.18); } }
    else if (name === "arp-up" || name === "arp-updown") {
      const ch = voiced(b), top = ch[0] + 12;
      const seq = name === "arp-up" ? [...ch, top] : [...ch, top, ...ch.slice(1).reverse()];
      for (let s = 0; s < 16; s++) hit(seq[s % seq.length], b * 4 + s / 4, s % 4 === 0 ? 105 : 85, 0.22);
    } else throw new Error(`no pattern ${name} (togeda patterns lists them)`);
  }
  return n;
}
