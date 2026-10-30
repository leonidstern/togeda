// The Slab's four motions (Leo 2026-10-30, round 2 of the moving logo page, "R2 They take
// turns"): Together, Playhead, Meter and Speaker. One file for both places that play them: the
// project loader imports it, and docs/site/build.mjs writes it into every guide page as an inline
// script (it drops the `export` words), so it stays plain JavaScript with no imports.
// Each motion draws into an empty svg and plays once with the browser's Web Animations; every one
// ends on the plain Slab, so the next can follow unseen. Reduced motion is the caller's to check.
//
// A look says how the Slab is colored where it plays (attributes for the parts):
//   dim  the unlit part, lit  the lit part, cut  a cut in the background's color,
//   px   one screen pixel in viewBox units (the meter's center line, its peak marks, the playhead),
//   peaks  draw the meter's peak marks beside the Slab (the svg needs room for them).

const NS = "http://www.w3.org/2000/svg";
export const SLAB = "M0 4.4H20V16H15.23A5.6 5.6 0 1 0 4.77 16H0Z";
const TOP = 4.4, BOT = 16, HT = BOT - TOP;
/** The order they take turns in. */
export const TURNS = ["together", "playhead", "meter", "speaker"];
let uid = 0;

function mk(tag, attrs, parent) {
  const e = document.createElementNS(NS, tag);
  for (const k in attrs) e.setAttribute(k, attrs[k]);
  if (parent) parent.appendChild(e);
  return e;
}
const rect = (x, y, width, height, look, parent) => mk("rect", { x, y, width, height, ...look }, parent);
function clipTo(svg, shape) {
  const id = "slab-motion-" + uid++;
  shape(mk("clipPath", { id }, mk("defs", {}, svg)));
  return mk("g", { "clip-path": `url(#${id})` }, svg);
}
// The Slab as a clip, with its unlit part drawn underneath.
function clipped(svg, look) {
  const g = clipTo(svg, (cp) => mk("path", { d: SLAB }, cp));
  rect(0, 4, 20, 12, look.dim, g);
  return g;
}
const origin = (e, at) => { e.style.transformBox = "fill-box"; e.style.transformOrigin = at; return e; };

/** The project loader's levels: one every 0.1 s for 3 s; the last is the first again. */
export function wave(phase) {
  const lv = Array.from({ length: 30 }, (_, i) =>
    Math.min(1, .5 + .42 * Math.abs(Math.sin(i * 1.13 + phase) * .7 + Math.sin(i * .31 + phase * .7) * .3)));
  lv.push(lv[0]);
  return lv;
}
/** Peak hold: 0.4 s, then a fall of 0.05 a step, worked out over two rounds so a loop joins up. */
export function peaks(lv) {
  let p = 0, hold = 0;
  const out = [];
  for (let round = 0; round < 2; round++) for (const v of lv) {
    if (v >= p) { p = v; hold = 4; } else if (hold > 0) hold--; else p = Math.max(v, p - .05);
    if (round === 1) out.push(p);
  }
  return out;
}

// The meter: from the plain Slab into 2.4 s of levels, then back up to the plain Slab.
const drop = (v) => ({ transform: `translateY(${((1 - v) * HT).toFixed(2)}px)` });
const STEPS = 24, SETTLE = 400, ONCE_T = 100 + STEPS * 100 + SETTLE;
function onceKf(lv) {
  const kf = [{ ...drop(1), offset: 0 }];
  for (let i = 0; i < STEPS; i++) kf.push({ ...drop(lv[i]), offset: (100 + i * 100) / ONCE_T });
  kf[kf.length - 1].easing = "cubic-bezier(.3,.7,.2,1)";
  kf.push({ ...drop(1), offset: 1 });
  return kf;
}
// What only shows while the meter moves (the center line, the peak marks) fades in and out.
const SHOWN = [{ opacity: 0, offset: 0 }, { opacity: 1, offset: 100 / ONCE_T }, { opacity: 1, offset: (ONCE_T - SETTLE) / ONCE_T }, { opacity: 0, offset: 1 }];

function meter(svg, look) {
  const g = clipped(svg, look);
  const lit = [rect(0, 4, 10, 12, look.lit, g), rect(10, 4, 10, 12, look.lit, g)];
  const line = rect(10 - look.px / 2, 4, look.px, 12.4, { ...look.cut, opacity: 0 }, svg);
  // The peak marks sit beside the Slab, as on the loader since pick 19.
  const pk = look.peaks ? [rect(-1.76, TOP, 1.12, look.px, { ...look.lit, opacity: 0 }, svg), rect(20.64, TOP, 1.12, look.px, { ...look.lit, opacity: 0 }, svg)] : [];
  const lv = [wave(0), wave(.9)], pv = lv.map(peaks);
  const play = () => [
    ...lit.map((r, i) => r.animate(onceKf(lv[i]), ONCE_T)),
    ...pk.flatMap((r, i) => [r.animate(onceKf(pv[i]), ONCE_T), r.animate(SHOWN, ONCE_T)]),
    line.animate(SHOWN, ONCE_T),
  ];
  // Standing still (reduced motion): the loader's meter as it always stood.
  play.still = () => {
    lit.forEach((r) => { r.style.transform = drop(.6).transform; });
    pk.forEach((r) => { r.style.transform = drop(.66).transform; r.setAttribute("opacity", "1"); });
    line.setAttribute("opacity", "1");
  };
  return play;
}

// A playhead crosses the Slab and lights it as it goes.
function playhead(svg, look) {
  const g = clipped(svg, look);
  const lit = origin(rect(0, 4, 20, 12, look.lit, g), "0 50%");
  const ph = rect(0, 4, look.px, 12, { ...look.lit, opacity: 0 }, svg);
  const T = 1700, end = .82, x = `translateX(${20 - look.px}px)`;
  return () => [
    lit.animate([{ transform: "scaleX(0)" }, { transform: "scaleX(1)", offset: end }, { transform: "scaleX(1)" }], T),
    ph.animate([{ transform: "translateX(0)", opacity: 1 }, { transform: x, opacity: 1, offset: end },
      { transform: x, opacity: 0, offset: end + .1 }, { transform: x, opacity: 0 }], T),
  ];
}

// The arch moves like a speaker cone: four kicks at 120 BPM. Only the hole moves.
function speaker(svg, look) {
  const g = clipTo(svg, (cp) => rect(0, 4, 20, 12, {}, cp));
  rect(0, TOP, 20, HT, look.lit, g);
  // the arch is a circle about (10, 14), r 5.6, in the background's color
  const hole = origin(mk("circle", { cx: 10, cy: 14, r: 5.6, ...look.cut }, g), "center");
  const hit = "cubic-bezier(.2,.9,.3,1)", back = "cubic-bezier(.3,0,.3,1)";
  const kf = [];
  for (let b = 0; b < 4; b++) {
    const o = b * .25;
    kf.push({ transform: "scale(1)", offset: o, easing: hit }, { transform: `scale(${1.22 - b * .04})`, offset: o + .025, easing: back },
      { transform: "scale(1)", offset: o + .18 });
  }
  kf.push({ transform: "scale(1)", offset: 1 });
  return () => [hole.animate(kf, 2000)];
}

// The two halves start apart and meet with a small bump, like two people joining a session.
function together(svg, look) {
  const id = "slab-motion-" + uid++;
  const defs = mk("defs", {}, svg);
  // the halves overlap a little in the middle, so no seam shows while they move
  mk("rect", { x: -4, y: 0, width: 14.25, height: 20 }, mk("clipPath", { id: id + "l" }, defs));
  mk("rect", { x: 9.75, y: 0, width: 14.25, height: 20 }, mk("clipPath", { id: id + "r" }, defs));
  // Once they have met, the whole Slab stands in for them: their edges, drawn twice where they
  // overlap, would leave a brighter dot on the top edge.
  const whole = mk("path", { d: SLAB, ...look.lit }, svg);
  const halves = ["l", "r"].map((side) => {
    const g = mk("g", { ...look.lit, opacity: 0 }, svg);
    mk("path", { d: SLAB, "clip-path": `url(#${id}${side})` }, g);
    return g;
  });
  const go = "cubic-bezier(.55,0,.35,1)";
  const at = (x, o) => ({ transform: `translateX(${x}px)`, opacity: o });
  return () => [
    whole.animate([{ opacity: 0 }, { opacity: 0, offset: .85 }, { opacity: 1, offset: .851 }, { opacity: 1 }], 1000),
    ...halves.map((g, i) => {
      const d = i ? 1 : -1;
      return g.animate([{ ...at(3 * d, .3), easing: go }, { ...at(0, 1), offset: .55, easing: "ease-out" }, { ...at(.6 * d, 1), offset: .7, easing: "ease-in" },
        { ...at(0, 1), offset: .85 }, { ...at(0, 0), offset: .851 }, { ...at(0, 0), offset: 1 }], 1000);
    }),
  ];
}

const MOTIONS = { together, playhead, meter, speaker };

/** Draws one motion into the svg (whatever was in it goes) and plays it once. */
export function playSlab(svg, name, look) {
  svg.replaceChildren();
  return MOTIONS[name](svg, look)();
}

/** The meter standing still, for reduced motion. */
export function stillMeter(svg, look) {
  svg.replaceChildren();
  meter(svg, look).still();
}
