// Sizes in TypeScript, read from the theme variables in ../theme.css, so the
// CanvasKit timeline and the panels next to it use one set of numbers (the
// ruler is as tall as the bar above the track headers, a timeline row as
// tall as its header).

const css = typeof document === "undefined" ? null : getComputedStyle(document.documentElement);
const px = (name: string, fallback: number) => parseFloat(css?.getPropertyValue(`--spacing-${name}`) ?? "") || fallback;

export const SIZE = {
  /** Bars: the timeline ruler, the panel tops. */
  bar: px("bar", 40),
  /** The timeline ruler (sections, bar numbers, play strip) and the bars level with it. */
  ruler: px("ruler", 56),
  /** Timeline rows: a track, one of its takes, the master. */
  track: px("track", 64),
  take: px("take", 32),
  master: px("master", 64),
  /** The picture track: its name, file, rate and size, start and guide audio lines. */
  picture: px("picture", 104),
  /** The mix lane on a reviewer's page (../review/), the one track there. */
  reviewMix: px("review-mix", 144),
};
