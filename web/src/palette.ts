// The palette in TypeScript, read from the theme variables in ./theme.css,
// so drawn parts (a review's waveform) and the panels share one set of colours.

const css = typeof document === "undefined" ? null : getComputedStyle(document.documentElement);
// The build's CSS minifier shortens colors (#ffffff to #fff); the canvas reads six digits, so they're spelled out again.
const v = (name: string, fallback: string) => {
  const c = css?.getPropertyValue(`--color-${name}`).trim() || fallback;
  return /^#[0-9a-f]{3}$/i.test(c) ? `#${c.slice(1).replace(/./g, "$&$&")}` : c;
};

/** Track colours by the model's colour index (CD-10); crates/project PALETTE holds the same in this order. Slots 3
 * and 9 are retired (they needed white label text, Leo 2026-12-01) and show as slot 1 (design/tokens.json). */
export const TRACK = ["#f18701", "#7678ed", "#f7b801", "#7678ed", "#f35b04", "#2ec4b6", "#e05780", "#4ea8de", "#e9c46a", "#7678ed", "#b8b8ff", "#8d99ae"]
  .map((c, i) => v(`track-${i}`, c));
/** The slots new tracks take, in order, and the colour menus offer: all but the retired ones. */
export const KEPT = [0, 1, 2, 4, 5, 6, 7, 8, 10, 11];
/** People's colours by the relay's colour index (CD-48): the kept track colours (Leo 2026-12-01, "reuse what we have"). */
export const PEOPLE = KEPT.map((i) => TRACK[i]);

/** A stable colour for a name (people without a presence colour). */
export function personColor(name: string): string {
  let h = 0;
  for (const ch of name) h = (h * 31 + ch.charCodeAt(0)) >>> 0;
  return PEOPLE[h % PEOPLE.length];
}

