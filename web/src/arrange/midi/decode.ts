// MIDI messages as MIDI Map mode sees them: which control sent it (a Src) and
// its value. Togeda Bridge hands over one complete message at a time
// (bridge/src/core/Midi.h).

/** A controller's knob, fader, button or pad: the port (by name), the kind of message, its channel and number. */
export type Src = {
  port: string; kind: "cc" | "note" | "pb"; ch: number; n: number;
  /** A 14-bit CC fader: CC n carries the top 7 bits and CC n+32 the rest. */
  hi?: boolean;
};
/** v: 0..127 (Pitch Bend 0..16383); on: a press (note on, or a CC at 64 and up). */
export type Msg = { kind: Src["kind"]; ch: number; n: number; v: number; on: boolean };

export function decode(d: number[]): Msg | null {
  if (d.length < 2) return null;
  const s = d[0], ch = s & 15, a = d[1] ?? 0, b = d[2] ?? 0;
  switch (s & 0xf0) {
    case 0x90: return { kind: "note", ch, n: a, v: b, on: b > 0 };
    case 0x80: return { kind: "note", ch, n: a, v: 0, on: false };
    case 0xb0: return d.length < 3 ? null : { kind: "cc", ch, n: a, v: b, on: b >= 64 };
    case 0xe0: return d.length < 3 ? null : { kind: "pb", ch, n: 0, v: a | (b << 7), on: true };
  }
  return null;
}

const NOTES = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];
/** C3 is note 60, as in Live. */
export const noteName = (n: number) => `${NOTES[n % 12]}${Math.floor(n / 12) - 2}`;

/** What the mapping list and the mapped control say: "CC 21 · Ch 1". */
export function srcText(s: Src, short = false): string {
  const what = s.kind === "cc" ? `CC ${s.n}` : s.kind === "note" ? `${short ? "" : "Note "}${noteName(s.n)}` : short ? "PB" : "Pitch Bend";
  return short ? what : `${what}${s.hi ? " (14-bit)" : ""} · Ch ${s.ch + 1}`;
}

export const sameSrc = (a: Src, b: Pick<Src, "port" | "kind" | "ch" | "n">) =>
  a.port === b.port && a.kind === b.kind && a.ch === b.ch && a.n === b.n;

/** The message that shows `v` (0..1) on the control: a LED, a motor fader, an encoder ring. */
export function encode(s: Src, v: number): number[] {
  const x = Math.max(0, Math.min(1, v));
  if (s.kind === "note") return [0x90 | s.ch, s.n, x >= 0.5 ? 127 : 0];
  if (s.kind === "pb") { const w = Math.round(x * 16383); return [0xe0 | s.ch, w & 127, w >> 7]; }
  if (s.hi && s.n < 32) { const w = Math.round(x * 16383); return [0xb0 | s.ch, s.n, w >> 7, 0xb0 | s.ch, s.n + 32, w & 127]; }
  return [0xb0 | s.ch, s.n, Math.round(x * 127)];
}

export type KnobMode = "auto" | "abs" | "rel2c" | "relbin" | "relsign";
export const KNOB_MODES: { id: KnobMode; label: string }[] = [
  { id: "auto", label: "Auto" },
  { id: "abs", label: "Absolute" },
  { id: "rel2c", label: "Relative (Two's Complement)" },
  { id: "relbin", label: "Relative (Binary Offset)" },
  { id: "relsign", label: "Relative (Signed Bit)" },
];

/** An endless encoder's step, in 127ths, or 0 for no move. */
export function relStep(mode: KnobMode, v: number): number {
  if (mode === "relbin") return v - 64;
  if (mode === "relsign") return v === 64 ? 0 : v < 64 ? v : -(v - 64);
  return v < 64 ? v : v - 128; // two's complement
}

/**
 * Endless encoders send the same small step again and again while turned
 * (1, 1, 1 or 127, 127), a knob with an end only sends a value when it
 * changes. So a value that comes three times in a row means an encoder, and
 * the values seen say which of the three ways it counts. null: not sure yet.
 */
export function detectKnob(seen: number[]): Exclude<KnobMode, "auto"> | null {
  const last = seen.slice(-3);
  if (last.length < 3 || last.some((v) => v !== last[0]) || last[0] === 0 || last[0] === 64) return null;
  const all = new Set(seen);
  const has = (lo: number, hi: number) => [...all].some((v) => v >= lo && v <= hi);
  if (has(113, 127)) return "rel2c";
  if (has(49, 63)) return "relbin";
  if (has(65, 79)) return has(1, 15) ? "relsign" : "relbin";
  if (has(1, 15)) return "rel2c";
  return null;
}
