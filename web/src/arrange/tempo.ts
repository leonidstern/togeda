// Tempo of an audio file, for warping (warping step 1): from its name
// ("Drums 92bpm"), from a WAV file's ACID chunk, or for a loop up to 30 s from
// its length, since a loop is a whole number of beats. Onsets pick which beat
// count fits and tell a loop from a one-shot or a pad. Our own code: the
// usual tempo libraries are GPL or AGPL.

/** A tempo as people read it: "120", with decimals only when it has them ("120.5"; Leo 2026-10-28). */
export const fmtBpm = (bpm: number) => String(Number(bpm.toFixed(2)));

export type TempoGuess = { bpm: number; from: "name" | "file" | "length" };

const MIN_BPM = 60, MAX_BPM = 200;
/** Longest file treated as a loop. */
export const LOOP_SECONDS = 30;

/** "Drum Loop 92bpm", "92 BPM Keys", "bpm_120_bass": the number next to "bpm". */
export function bpmFromName(name: string): number | null {
  const m = /(?:^|[^\d.])(\d{2,3}(?:\.\d{1,2})?)\s*[-_ ]?\s*bpm(?![a-z])/i.exec(name) ?? /bpm\s*[-_ ]?\s*(\d{2,3}(?:\.\d{1,2})?)(?!\d)/i.exec(name);
  const v = m ? Number(m[1]) : NaN;
  return v >= MIN_BPM / 2 && v <= MAX_BPM * 2 ? v : null;
}

/**
 * The tempo in a WAV file's ACID chunk (Acidized loops from sample packs).
 * Layout: flags u32 (bit 0: one-shot), root note u16, 2 + 4 bytes unused,
 * beats u32, meter u16 + u16, tempo f32. One-shots have no tempo.
 */
export function bpmFromAcid(bytes: ArrayBuffer): number | null {
  const v = new DataView(bytes);
  const tag = (at: number) => String.fromCharCode(v.getUint8(at), v.getUint8(at + 1), v.getUint8(at + 2), v.getUint8(at + 3));
  if (bytes.byteLength < 12 || tag(0) !== "RIFF" || tag(8) !== "WAVE") return null;
  for (let at = 12; at + 8 <= bytes.byteLength;) {
    const size = v.getUint32(at + 4, true);
    if (tag(at) === "acid" && size >= 24 && at + 8 + 24 <= bytes.byteLength) {
      if (v.getUint32(at + 8, true) & 1) return null;
      const bpm = v.getFloat32(at + 8 + 20, true);
      return bpm >= 20 && bpm <= 999 ? Math.round(bpm * 100) / 100 : null;
    }
    at += 8 + size + (size & 1);
  }
  return null;
}

/**
 * The same from a WAV file, reading only the chunk headers and the acid
 * chunk (stress X4: reading whole files held up a big import).
 */
export async function bpmFromAcidFile(f: Blob): Promise<number | null> {
  const read = async (at: number, n: number) => new DataView(await f.slice(at, at + n).arrayBuffer());
  const tag = (v: DataView, at: number) => String.fromCharCode(v.getUint8(at), v.getUint8(at + 1), v.getUint8(at + 2), v.getUint8(at + 3));
  try {
    const head = await read(0, 12);
    if (head.byteLength < 12 || tag(head, 0) !== "RIFF" || tag(head, 8) !== "WAVE") return null;
    for (let at = 12; at + 8 <= f.size;) { // chunk headers only: a file may have any number of chunks before acid
      const h = await read(at, 8);
      const size = h.getUint32(4, true);
      if (tag(h, 0) === "acid" && size >= 24) {
        const c = await read(at + 8, 24);
        if (c.byteLength < 24 || c.getUint32(0, true) & 1) return null;
        const bpm = c.getFloat32(20, true);
        return bpm >= 20 && bpm <= 999 ? Math.round(bpm * 100) / 100 : null;
      }
      at += 8 + size + (size & 1);
    }
  } catch { /* unreadable: no tempo from it */ }
  return null;
}

const HOP = 512;
/** The rise from one hop to the next that counts as a hit. */
const ONSET_DB = 3;

/** Onset strength per hop: the rise in loudness (dB) of the mono mix, never negative. */
function onsetEnvelope(channels: Float32Array[], frames: number): Float32Array {
  const hops = Math.floor(frames / HOP);
  const level = new Float32Array(hops);
  for (let h = 0; h < hops; h++) {
    let e = 0;
    for (const ch of channels) for (let i = h * HOP, end = i + HOP; i < end; i++) e += ch[i] * ch[i];
    level[h] = 10 * Math.log10(e / (HOP * channels.length) + 1e-10);
  }
  const out = new Float32Array(hops);
  for (let h = 1; h < hops; h++) out[h] = Math.max(0, level[h] - level[h - 1]);
  return out;
}

/**
 * A loop's tempo from its length: every beat count from 2 to 64 gives a
 * tempo, and the onsets' self-similarity at that beat, weighted towards
 * 120 BPM, picks the best fit. Null when the audio has no
 * steady pulse (a one-shot, a pad, speech) or is not a loop's length.
 */
export function bpmFromLoop(channels: Float32Array[], frames: number, rate: number): number | null {
  const seconds = frames / rate;
  if (seconds < 1 || seconds > LOOP_SECONDS || !channels.length) return null;
  const env = onsetEnvelope(channels, frames);
  const n = env.length;
  // Hits, not wobble: a steady tone or noise varies by a fraction of a dB from
  // hop to hop, a pattern that repeats as evenly as any beat does (test
  // 2026-10-28 E4: a 1 kHz sine came in warped at 72 BPM). A loop has real
  // onsets, a few dB each, at least one every two seconds.
  let hits = 0;
  for (let h = 0; h < n; h++) if (env[h] >= ONSET_DB && !(env[h - 1] >= ONSET_DB)) hits++;
  if (hits < Math.max(2, seconds / 2)) return null;
  let mean = 0;
  for (const x of env) mean += x;
  mean /= n || 1;
  const z = env.map((x) => x - mean);
  let energy = 0;
  for (const x of z) energy += x * x;
  if (!(energy > 0)) return null;
  // Circular autocorrelation: a loop wraps around. Lags in hops, fractional.
  const ac = (lag: number) => {
    const l0 = Math.floor(lag), f = lag - l0;
    let a = 0, b = 0;
    for (let i = 0; i < n; i++) { a += z[i] * z[(i + l0) % n]; b += z[i] * z[(i + l0 + 1) % n]; }
    return ((1 - f) * a + f * b) / energy;
  };
  const hopsPerSecond = rate / HOP;
  let best: { bpm: number; score: number } | null = null;
  for (let beats = 2; beats <= 64; beats++) {
    const bpm = (beats * 60) / seconds;
    if (bpm < MIN_BPM || bpm > MAX_BPM) continue;
    const lag = (60 / bpm) * hopsPerSecond;
    if (lag < 4) continue;
    // The beat and the half beat both repeat in groove-based loops. A drum
    // pattern also repeats every two beats, so half the tempo scores well too:
    // a weight an octave wide around 120 BPM picks the usual reading.
    const o = Math.log2(bpm / 120);
    const score = (ac(lag) + 0.5 * ac(lag / 2)) * Math.exp(-0.5 * o * o);
    if (!best || score > best.score) best = { bpm, score };
  }
  if (!best) return null;
  // A steady pulse: the beat repeats clearly better than lags between beats do.
  const lag = (60 / best.bpm) * hopsPerSecond;
  let off = 0, k = 0;
  for (const f of [0.3, 0.37, 0.63, 0.7]) { off += ac(lag * f); k++; }
  if (ac(lag) < 0.25 || ac(lag) - off / k < 0.2) return null;
  // Decoders add a few ms (MP3 padding): a tempo near a whole number is that number. Otherwise
  // the exact fit: Warp shows it whole and pins the loop's length with markers (main.tsx warpLoop).
  const r = Math.round(best.bpm);
  return Math.abs(best.bpm - r) < best.bpm * 0.003 ? r : Math.round(best.bpm * 100) / 100;
}

/** The best guess for a file: its name, then its ACID chunk, then its length. */
export function guessTempo(name: string, channels: Float32Array[] | null, frames: number, rate: number,
  acid: number | null = null): TempoGuess | null {
  const fromName = bpmFromName(name);
  if (fromName) return { bpm: fromName, from: "name" };
  if (acid) return { bpm: acid, from: "file" };
  const fromLength = channels ? bpmFromLoop(channels, frames, rate) : null;
  return fromLength ? { bpm: fromLength, from: "length" } : null;
}

/** Found beats in a file: their frames, the tempo, which beat starts the first bar. */
export type Beats = { beats: ArrayLike<number>; bpm: number; downbeat: number };

/**
 * Auto-Warp's beats made usable (gap plan step 5): a tracker can lock onto
 * every eighth (a kick at 100 read as 199) or every half note. A tempo past
 * 180 or under 70 moves by octaves into that range, to the octave nearest
 * the song's tempo where the clip sits, keeping the beats in step (every
 * other one, or one between each). Then the tempo is a whole number (Leo
 * 2026-10-28: found tempos are whole, only typed ones have decimals), so a
 * loop made at 120 isn't read as 119.84.
 */
export function settleBeats(b: Beats, near: number): Beats {
  let beats = Array.from(b.beats), bpm = b.bpm, downbeat = b.downbeat;
  const LO = 70, HI = 180;
  if (bpm > HI || bpm < LO) {
    const options = [-2, -1, 1, 2].map((k) => bpm * 2 ** k).filter((x) => x >= LO && x <= HI);
    const to = options.sort((x, y) => Math.abs(Math.log(x / near)) - Math.abs(Math.log(y / near)))[0];
    while (to && bpm > to * 1.5 && beats.length >= 16) {
      const keep = beats.filter((_, i) => (((i - downbeat) % 2) + 2) % 2 === 0);
      downbeat = keep.indexOf(beats[downbeat]);
      beats = keep; bpm /= 2;
    }
    while (to && bpm < to / 1.5 && beats.length >= 2) {
      const more: number[] = [];
      beats.forEach((f, i) => { more.push(f); if (i + 1 < beats.length) more.push(Math.round((f + beats[i + 1]) / 2)); });
      beats = more; bpm *= 2; downbeat *= 2;
    }
  }
  return { beats, bpm: Math.round(bpm), downbeat: Math.max(0, downbeat) };
}
