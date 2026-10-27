// A warped clip's map from its source frames to its own beats (warping step
// 2, ENG-81). Warp markers pin a source frame to a beat; between two markers
// the audio plays at the speed their spacing gives, and before the first or
// after the last it runs at the Seg. BPM (`wb`), so moving a marker changes
// timing only between its neighbours (PUX-226). With no markers the whole
// file runs at the Seg. BPM. Beats are the clip's own: moving the clip
// changes nothing here.

/** One warp marker: source frame `f` plays on the clip's beat `b`. Stored as the clip key `wm:<f>` → b. */
export type WarpMarker = { f: number; b: number };

/** At most this many markers per clip (a marker on every beat of a 6-minute song at 160 BPM is 960). */
export const MAX_MARKERS = 1000;
/** Markers closer than this (in beats) can't be dragged past each other. */
export const MIN_MARKER_BEATS = 1 / 64;

export class WarpMap {
  /** Source frames per beat outside the markers. */
  readonly fpb: number;
  constructor(readonly markers: readonly WarpMarker[], wb: number, rate: number) {
    this.fpb = (rate * 60) / wb;
  }

  /** The clip beat source frame `f` plays on. */
  beat(f: number): number {
    const m = this.markers;
    if (!m.length) return f / this.fpb;
    if (f <= m[0].f) return m[0].b + (f - m[0].f) / this.fpb;
    const last = m[m.length - 1];
    if (f >= last.f) return last.b + (f - last.f) / this.fpb;
    let lo = 0, hi = m.length - 1; // m[lo].f <= f < m[hi].f
    while (hi - lo > 1) { const mid = (lo + hi) >> 1; if (m[mid].f <= f) lo = mid; else hi = mid; }
    return m[lo].b + ((f - m[lo].f) * (m[hi].b - m[lo].b)) / (m[hi].f - m[lo].f);
  }

  /** The source frame heard on clip beat `b` (not rounded). */
  frame(b: number): number {
    const m = this.markers;
    if (!m.length) return b * this.fpb;
    if (b <= m[0].b) return m[0].f + (b - m[0].b) * this.fpb;
    const last = m[m.length - 1];
    if (b >= last.b) return last.f + (b - last.b) * this.fpb;
    let lo = 0, hi = m.length - 1;
    while (hi - lo > 1) { const mid = (lo + hi) >> 1; if (m[mid].b <= b) lo = mid; else hi = mid; }
    return m[lo].f + ((b - m[lo].b) * (m[hi].f - m[lo].f)) / (m[hi].b - m[lo].b);
  }

  /** A short text that changes whenever the map does (render keys, drawing caches). */
  sig(): string { return `${this.fpb}|${this.markers.map((m) => `${m.f}:${m.b}`).join(",")}`; }
}

/**
 * Markers from a clip's `wm:<frame>` keys: in frame order, dropping any whose
 * beat doesn't come after the one before (two people dragging neighbours
 * past each other at once), so every peer reads the same map.
 */
export function readMarkers(entries: Iterable<[string, unknown]>): WarpMarker[] {
  const all: WarpMarker[] = [];
  for (const [k, v] of entries) {
    if (!k.startsWith("wm:")) continue;
    const f = Number(k.slice(3));
    if (!Number.isInteger(f) || f < 0 || f > 2 ** 31 || typeof v !== "number" || !Number.isFinite(v) || Math.abs(v) > 1e6) continue;
    all.push({ f, b: v });
  }
  all.sort((a, b) => a.f - b.f);
  const out: WarpMarker[] = [];
  for (const m of all) if (!out.length || m.b > out[out.length - 1].b) out.push(m);
  return out.slice(0, MAX_MARKERS);
}
