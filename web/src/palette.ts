// The palette in TypeScript, read from the theme variables in ./theme.css,
// so the CanvasKit timeline and the panels share one set of colours.

const css = typeof document === "undefined" ? null : getComputedStyle(document.documentElement);
const v = (name: string, fallback: string) => css?.getPropertyValue(`--color-${name}`).trim() || fallback;

/** Presence colours by the relay's colour index (CD-48). */
export const PEOPLE = ["#0a84ff", "#ff375f", "#30d158", "#ffd60a", "#bf5af2", "#ff9f0a", "#64d2ff", "#5e5ce6", "#ff453a", "#ac8e68", "#66d4cf", "#ff6482"]
  .map((c, i) => v(`person-${i}`, c));
/** Track colours by the model's colour index (CD-10); arrange/main.tsx COLOR_NAMES names them in this order. */
export const TRACK = ["#f18701", "#7678ed", "#f7b801", "#3d348b", "#f35b04", "#2ec4b6", "#e05780", "#4ea8de", "#e9c46a", "#9d4edd", "#b8b8ff", "#8d99ae"]
  .map((c, i) => v(`track-${i}`, c));

/** Colours the canvas draws with. */
export const C = {
  arrange: v("arrange", "#1a1a1b"),
  track: v("cv-track", "#1c1c1e"),
  lane: v("cv-lane", "#18181a"),
  main: v("cv-main", "#161617"),
  drop: v("cv-drop", "#24324a"),
  accent: v("accent", "#0a84ff"),
  selected: v("cv-selected", "#232326"),
  bar: v("cv-bar", "#2c2c2e"),
  beat: v("cv-beat", "#222224"),
  ruler: v("cv-ruler", "#242426"),
  markers: v("cv-markers", "#202022"),
  section: v("cv-section", "#2a2a2c"),
  tickBar: v("cv-tick-bar", "#636366"),
  tick: v("cv-tick", "#48484a"),
  marker: v("cv-marker", "#3a3a3c"),
  rulerBars: v("cv-ruler-bars", "#4a4a4c"),
  rulerPlay: v("cv-ruler-play", "#424244"),
  rulerTick: v("cv-ruler-tick", "#8e8e93"),
  rulerLine: v("cv-ruler-line", "#2c2c2e"),
  rulerBeat: v("cv-ruler-beat", "#38383a"),
  rulerText: v("cv-ruler-text", "#d1d1d6"),
  selTime: v("cv-sel-time", "#a3d2e5"),
  line: v("line", "#000000"),
  ctl: v("ctl", "#48484a"),
  text: v("text", "#e5e5e7"),
  text2: v("text2", "#a1a1a6"),
  ink: v("ink", "#1c1c1e"),
  green: v("green", "#30d158"),
  red: v("red", "#ff453a"),
  white: "#ffffff",
};

/** A stable colour for a name (people without a presence colour). */
export function personColor(name: string): string {
  let h = 0;
  for (const ch of name) h = (h * 31 + ch.charCodeAt(0)) >>> 0;
  return PEOPLE[h % PEOPLE.length];
}
