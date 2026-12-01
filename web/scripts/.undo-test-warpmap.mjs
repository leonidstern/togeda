const MAX_MARKERS = 1e3;
const MIN_MARKER_BEATS = 1 / 64;
class WarpMap {
  constructor(markers, wb, rate) {
    this.markers = markers;
    this.fpb = rate * 60 / wb;
  }
  /** Source frames per beat outside the markers. */
  fpb;
  /** The clip beat source frame `f` plays on. */
  beat(f) {
    const m = this.markers;
    if (!m.length) return f / this.fpb;
    if (f <= m[0].f) return m[0].b + (f - m[0].f) / this.fpb;
    const last = m[m.length - 1];
    if (f >= last.f) return last.b + (f - last.f) / this.fpb;
    let lo = 0, hi = m.length - 1;
    while (hi - lo > 1) {
      const mid = lo + hi >> 1;
      if (m[mid].f <= f) lo = mid;
      else hi = mid;
    }
    return m[lo].b + (f - m[lo].f) * (m[hi].b - m[lo].b) / (m[hi].f - m[lo].f);
  }
  /** The source frame heard on clip beat `b` (not rounded). */
  frame(b) {
    const m = this.markers;
    if (!m.length) return b * this.fpb;
    if (b <= m[0].b) return m[0].f + (b - m[0].b) * this.fpb;
    const last = m[m.length - 1];
    if (b >= last.b) return last.f + (b - last.b) * this.fpb;
    let lo = 0, hi = m.length - 1;
    while (hi - lo > 1) {
      const mid = lo + hi >> 1;
      if (m[mid].b <= b) lo = mid;
      else hi = mid;
    }
    return m[lo].f + (b - m[lo].b) * (m[hi].f - m[lo].f) / (m[hi].b - m[lo].b);
  }
  /** A short text that changes whenever the map does (render keys, drawing caches). */
  sig() {
    return `${this.fpb}|${this.markers.map((m) => `${m.f}:${m.b}`).join(",")}`;
  }
}
function readMarkers(entries) {
  const all = [];
  for (const [k, v] of entries) {
    if (!k.startsWith("wm:")) continue;
    const f = Number(k.slice(3));
    if (!Number.isInteger(f) || f < 0 || f > 2 ** 31 || typeof v !== "number" || !Number.isFinite(v) || Math.abs(v) > 1e6) continue;
    all.push({ f, b: v });
  }
  all.sort((a, b) => a.f - b.f);
  const out = [];
  for (const m of all) if (!out.length || m.b > out[out.length - 1].b) out.push(m);
  return out.slice(0, MAX_MARKERS);
}
export {
  MAX_MARKERS,
  MIN_MARKER_BEATS,
  WarpMap,
  readMarkers
};
