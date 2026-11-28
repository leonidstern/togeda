// The palette in TypeScript, read from the theme variables in ./theme.css,
// so the CanvasKit timeline and the panels share one set of colours.

const css = typeof document === "undefined" ? null : getComputedStyle(document.documentElement);
// The build's CSS minifier shortens colors (#ffffff to #fff); the canvas reads six digits, so they're spelled out again.
const v = (name: string, fallback: string) => {
  const c = css?.getPropertyValue(`--color-${name}`).trim() || fallback;
  return /^#[0-9a-f]{3}$/i.test(c) ? `#${c.slice(1).replace(/./g, "$&$&")}` : c;
};

/** Presence colours by the relay's colour index (CD-48). */
export const PEOPLE = ["#0a84ff", "#ff375f", "#30d158", "#ffd60a", "#bf5af2", "#ff9f0a", "#64d2ff", "#5e5ce6", "#ff453a", "#ac8e68", "#66d4cf", "#ff6482"]
  .map((c, i) => v(`person-${i}`, c));
/** Track colours by the model's colour index (CD-10); COLOR_NAMES names them in this order. */
export const TRACK = ["#f18701", "#7678ed", "#f7b801", "#3d348b", "#f35b04", "#2ec4b6", "#e05780", "#4ea8de", "#e9c46a", "#9d4edd", "#b8b8ff", "#8d99ae"]
  .map((c, i) => v(`track-${i}`, c));

/** The track colors' names, by index (Track Color menus, Project Conventions). */
export const COLOR_NAMES = ["Orange", "Periwinkle", "Amber", "Indigo", "Vermilion", "Teal", "Pink", "Sky", "Sand", "Purple", "Lilac", "Gray"];

/** Colours the canvas draws with: the same nine greys as the panels (theme.css), by what they paint here. */
export const C = {
  arrange: v("lane", "#1c1c1e"),
  track: v("lane", "#1c1c1e"),
  lane: v("well", "#161617"),
  main: v("well", "#161617"),
  accent: v("accent", "#0a84ff"),
  selected: v("raised", "#222224"),
  bar: v("panel", "#2c2c2e"),
  beat: v("raised", "#222224"),
  /** The grid on the selected lane, one grey up, so it still shows through the lane's tint (Leo 2026-10-28). */
  selBar: v("seg", "#3a3a3c"),
  selBeat: v("side", "#262628"),
  ruler: v("side", "#262628"),
  markers: v("raised", "#222224"),
  section: v("panel", "#2c2c2e"),
  tickBar: v("sel", "#636366"),
  tick: v("ctl", "#48484a"),
  marker: v("seg", "#3a3a3c"),
  rulerBars: v("ctl", "#48484a"),
  rulerPlay: v("ruler-play", "#424244"),
  rulerTick: v("ruler-tick", "#8e8e93"),
  rulerLine: v("panel", "#2c2c2e"),
  rulerBeat: v("seg", "#3a3a3c"),
  rulerText: v("ruler-text", "#d1d1d6"),
  selTime: v("sel-time", "#a3d2e5"),
  line: v("line", "#000000"),
  ctl: v("ctl", "#48484a"),
  seg: v("seg", "#3a3a3c"),
  panel: v("panel", "#2c2c2e"),
  sel: v("sel", "#636366"),
  text: v("text", "#e5e5e7"),
  text2: v("text2", "#a1a1a6"),
  text3: v("text3", "#6e6e73"),
  ink: v("ink", "#1c1c1e"),
  green: v("green", "#30d158"),
  yellow: v("yellow", "#ffd60a"),
  red: v("red", "#ff453a"),
  white: v("white", "#ffffff"),
};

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
  return l < 120 ? C.white : "var(--color-ink)";
}
