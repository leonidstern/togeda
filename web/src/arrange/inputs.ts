// A track's Input (Pro Tools' word): what a take on it records. None
// (null, the default: Leo 2026-11-10, "input should be none by default, not
// microphone"), the microphone ("mic": the browser's input), another
// track's output (its id),
// or, in the Togeda app with an audio interface, one of the interface's
// input pairs ("hw:0" is In 1-2; Leo 2026-11-10, recording rec 1). Interface
// inputs record in Native (the window's engine), where the app plays and records
// on the interface's own clock, so a take lands where it was played.
import type { HardwareStatus } from "./bridge/messages";

const PREFIX = "hw:";
/** The Input that records the browser's microphone. */
export const MIC = "mic";
/** An Input that isn't a track: the microphone or an interface pair. */
export const deviceInput = (input: string | null | undefined) => input === MIC || inputPair(input) !== null;

/** The interface input pair an Input names (0 is In 1-2), or null. */
export function inputPair(input: string | null | undefined): number | null {
  if (!input?.startsWith(PREFIX)) return null;
  const n = Number(input.slice(PREFIX.length));
  return Number.isInteger(n) && n >= 0 && n < 16 ? n : null;
}
export const pairInput = (pair: number) => `${PREFIX}${pair}`;
export const pairName = (pair: number) => `In ${pair * 2 + 1}-${pair * 2 + 2}`;

/** The input pairs to offer: the open interface's, else the one picked (or the first), none without one. */
export function interfacePairs(hw: HardwareStatus | null): number[] {
  if (!hw) return [];
  const dev = hw.device ?? hw.devices.find((d) => d.id === hw.picked) ?? hw.devices[0];
  return [...Array(Math.min(16, Math.floor((dev?.ins ?? 0) / 2))).keys()];
}
