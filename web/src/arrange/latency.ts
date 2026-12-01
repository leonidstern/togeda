// Output latency (Leo 2026-10-27). The shell creates the AudioContext so it
// can ask for the smallest buffer the browser allows ("low", latencyHint 0)
// or a larger, safer one ("safe", "balanced"). Low is the default. Chrome
// reports dropouts (AudioContext.playbackStats); when Low drops out, the
// engine moves to Safe by itself, as O11 Session's 10 to 20 ms fallback does.
// Safari has no dropout API, so there the user switches by hand.
//
// The engine runs at 48 kHz (the timeline rate). An output device at another
// rate makes the browser resample, which adds latency, so the Audio menu
// tells the user to set the device to 48 kHz.
import { appState } from "../appState";

export type LatencyMode = "low" | "safe";
export const ENGINE_RATE = 48000;

const KEY = "daw-latency";

export function savedMode(): LatencyMode {
  try {
    return appState.getItem(KEY) === "safe" ? "safe" : "low";
  } catch {
    return "low";
  }
}
export function saveMode(mode: LatencyMode) {
  try {
    appState.setItem(KEY, mode);
  } catch {
    // storage blocked: the choice lasts until reload
  }
}

export function createContext(mode: LatencyMode): AudioContext {
  return new AudioContext({ latencyHint: mode === "low" ? 0 : "balanced", sampleRate: ENGINE_RATE });
}

/** The output device's own rate: what a context without a sampleRate gets. */
export async function deviceRate(): Promise<number | null> {
  try {
    const probe = new AudioContext();
    const rate = probe.sampleRate;
    await probe.close();
    return rate;
  } catch {
    return null;
  }
}

type PlaybackStats = { underrunEvents?: number };
/** Chrome only; null elsewhere. */
export function dropouts(ctx: AudioContext): number | null {
  const s = (ctx as AudioContext & { playbackStats?: PlaybackStats }).playbackStats;
  return typeof s?.underrunEvents === "number" ? s.underrunEvents : null;
}

/** Output latency above this is likely Bluetooth (ENG-120). */
export const HIGH_LATENCY_MS = 80;

/** Dropouts within this window, at Low, move the engine to Safe. */
export const BACKOFF_EVENTS = 3;
export const BACKOFF_WINDOW_MS = 10_000;

/** Counts dropout events over a sliding window. Feed it the running total. */
export class DropoutWatch {
  private last: number | null = null;
  private events: number[] = [];

  reset() {
    this.last = null;
    this.events = [];
  }
  /** Takes the running total without counting what's new: dropouts while
   *  nothing plays are silent, so they don't move the engine to Safe. */
  skip(total: number) {
    this.last = total;
  }
  /** True when the window holds BACKOFF_EVENTS or more. */
  update(total: number, now: number): boolean {
    if (this.last !== null && total > this.last) {
      for (let i = this.last; i < total; i++) this.events.push(now);
    }
    this.last = total;
    this.events = this.events.filter((t) => now - t < BACKOFF_WINDOW_MS);
    return this.events.length >= BACKOFF_EVENTS;
  }
}

/** A plug-in's latency in samples at the engine rate, as "2.9 ms" (Leo 2026-10-31: on insert lines and cards). */
export const fmtLatency = (samples: number) => `${((samples / ENGINE_RATE) * 1000).toFixed(1)} ms`;
