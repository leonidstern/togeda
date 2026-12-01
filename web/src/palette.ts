// The palette in TypeScript, read from the theme variables in ./theme.css,
// so the CanvasKit timeline and the panels share one set of colours.

const css = typeof document === "undefined" ? null : getComputedStyle(document.documentElement);
// The build's CSS minifier shortens colors (#ffffff to #fff); the canvas reads six digits, so they're spelled out again.
const v = (name: string, fallback: string) => {
  const c = css?.getPropertyValue(`--color-${name}`).trim() || fallback;
  return /^#[0-9a-f]{3}$/i.test(c) ? `#${c.slice(1).replace(/./g, "$&$&")}` : c;
};

/** Track colours by the model's colour index (CD-10); arrange/main.tsx COLOR_NAMES names them in this order. */
export const TRACK = ["#f18701", "#7678ed", "#f7b801", "#3d348b", "#f35b04", "#2ec4b6", "#e05780", "#4ea8de", "#e9c46a", "#9d4edd", "#b8b8ff", "#8d99ae"]
  .map((c, i) => v(`track-${i}`, c));
/** People's colours by the relay's colour index (CD-48): the track colours (Leo 2026-12-01, "reuse what we have"). */
export const PEOPLE = TRACK;

/** Colours the canvas draws with (design/tokens.json). Surfaces are the soft fills' solid twins (a fill where it usually
 * sits), so a part drawn over the grid or another clip covers it; text is white at the panels' opacities. */
export const C = {
  arrange: v("page", "#1c1c1e"),
  track: v("page", "#1c1c1e"),
  lane: v("sunk-solid", "#161618"),
  main: v("sunk-solid", "#161618"),
  accent: v("accent", "#0a84ff"),
  selected: v("fill-1-solid", "#252527"),
  bar: v("fill-2-solid", "#2e2e30"),
  beat: v("fill-1-solid", "#252527"),
  /** The grid on the selected lane, one step up, so it still shows through the lane's tint (Leo 2026-10-28). */
  selBar: v("fill-2-twice-solid", "#3f3f41"),
  selBeat: v("fill-2-solid", "#2e2e30"),
  ruler: v("fill-1-solid", "#252527"),
  markers: v("fill-1-solid", "#252527"),
  section: v("fill-2-solid", "#2e2e30"),
  tickBar: v("fill-4-solid", "#656567"),
  tick: v("fill-3-solid", "#474749"),
  marker: v("fill-2-twice-solid", "#3f3f41"),
  rulerBars: v("fill-3-solid", "#474749"),
  rulerPlay: v("fill-2-twice-solid", "#3f3f41"),
  rulerTick: v("ruler-tick", "#8e8e8f"),
  rulerLine: v("fill-2-solid", "#2e2e30"),
  rulerBeat: v("fill-2-twice-solid", "#3f3f41"),
  rulerText: v("ruler-text", "#d3d3d4"),
  selTime: v("sel-time", "#a3d2e5"),
  line: v("edge", "#000000"),
  ctl: v("fill-3-solid", "#474749"),
  seg: v("fill-2-twice-solid", "#3f3f41"),
  panel: v("fill-2-solid", "#2e2e30"),
  sel: v("fill-4-solid", "#656567"),
  /** Text at the panels' opacities (the canvas reads rgb(… / n%) too). */
  text: v("fg", "rgb(255 255 255 / 88%)"),
  text2: v("fg-2", "rgb(255 255 255 / 60%)"),
  text3: v("fg-3", "rgb(255 255 255 / 36%)"),
  ink: v("page", "#1c1c1e"),
  page: v("page", "#1c1c1e"),
  green: v("level", "#30d158"),
  yellow: v("warning", "#ffd60a"),
  red: v("danger", "#ff453a"),
  /** Orange was dropped (Leo 2026-12-01): what drew orange draws amber. */
  orange: v("warning", "#ffd60a"),
  /** Vibe words on the Plan row: amethyst, a track colour. */
  vibe: v("track-9", "#9d4edd"),
  white: v("white", "#ffffff"),
};

/** A soft colour made solid over the page, as #rrggbb, for code that needs six digits (a row's colour line). */
export function solid(c: string): string {
  const m = c.startsWith("rgb") ? c.match(/[\d.]+/g)!.map(Number) : null;
  if (!m) return c;
  const a = m.length > 3 ? m[3] / (/%/.test(c) ? 100 : 1) : 1;
  const page = parseInt(C.page.slice(1), 16);
  return "#" + [16, 8, 0].map((s, i) => Math.round(((page >> s) & 255) * (1 - a) + m[i] * a).toString(16).padStart(2, "0")).join("");
}

/** A stable colour for a name (people without a presence colour). */
export function personColor(name: string): string {
  let h = 0;
  for (const ch of name) h = (h * 31 + ch.charCodeAt(0)) >>> 0;
  return PEOPLE[h % PEOPLE.length];
}

/** Text on a track colour: dark on light colours, white on dark ones. */
export function inkOn(hex: string): string {
  const n = parseInt(hex.slice(1, 7), 16);
  const l = ((n >> 16) & 255) * 0.299 + ((n >> 8) & 255) * 0.587 + (n & 255) * 0.114;
  return l < 120 ? C.white : "var(--color-page)";
}
