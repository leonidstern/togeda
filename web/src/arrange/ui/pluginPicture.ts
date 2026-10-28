// Pictures for well-known kinds of plug-in on Track View's devices (Leo
// 2026-10-27, mockup https://claude.ai/artifact/PQRDsH43JzHXEyAnH2vyPA): an
// EQ curve, a compressor's curve, delay taps and a reverb tail; and (Leo's
// picks from https://claude.ai/artifact/N5FYSBBZ2R145jPfjstPiE) a filter's
// curve, a saturator's transfer curve, a modulation or tremolo LFO, a
// bitcrusher's steps and a stereo width arc. Our own
// drawings, never a vendor's look. The kind comes from what the plug-in says
// it is (VST3 sub-categories, CLAP features, AU tags), else its name, else its
// parameter names; values come from the plug-in's own text ("1.2 kHz",
// "-12.0 dB"), so they read the same as in its window. When a picture needs a
// parameter that isn't there, there's no picture: the device keeps its knobs.

export type Kind = "eq" | "dyn" | "delay" | "reverb" | "filter" | "trem" | "mod" | "crush" | "sat" | "width" | "denoise" | "deess";
/** What the picture reads: a parameter's name, text, unit and 0..1 value. */
export type PParam = { i: number; id: string; name: string; unit: string; text: string; v: number; steps: number; def?: number };

export type Shape = "bell" | "lshelf" | "hshelf" | "lcut" | "hcut" | "notch";
export type Band = { f: number; g: number; q: number; shape: Shape; on: boolean; label: string; knobs: PParam[] };
export type Picture =
  | { kind: "eq"; bands: Band[]; out: PParam | null; approx: boolean; measured?: boolean }
  | { kind: "dyn"; th: number; ratio: number; approx: boolean; knobs: PParam[]; gate: boolean; mk: number }
  | { kind: "delay"; seconds: number | null; beats: number | null; fb: number; mix: number; approx: boolean; knobs: PParam[] }
  | { kind: "reverb"; decay: number; pre: number; damp: number; mix: number; approx: boolean; knobs: PParam[] }
  | { kind: "filter"; f: number; q: number; type: FilterType; slope: number; approx: boolean; knobs: PParam[] }
  | { kind: "sat"; drive: number; hard: boolean; approx: boolean; knobs: PParam[] }
  | { kind: "lfo"; what: "mod" | "trem" | "pan"; hz: number | null; beats: number | null; rate: string; depth: number; approx: boolean; knobs: PParam[]; bpm?: number }
  | { kind: "crush"; bits: number | null; hz: number | null; approx: boolean; knobs: PParam[] }
  | { kind: "width"; width: number; approx: boolean; knobs: PParam[] }
  | { kind: "denoise"; amount: string | null; approx: boolean; knobs: PParam[] }
  | { kind: "deess"; f: number; lo: number; hi: number; th: number | null; plosive: boolean; approx: boolean; knobs: PParam[] };
export type FilterType = "lp" | "hp" | "bp" | "notch";

const KIND_WORDS: [Kind, RegExp][] = [
  // dialogue tools for TV and film (Leo 2026-10-28): before the dynamics, which their tags often say
  ["deess", /de-?ess|sibilan|de-?plos|plosive|\bpro-?ds\b/],
  ["denoise", /de-?nois|noise.?(reduc|remov|suppress)|restoration|de-?reverb|de-?hum|de-?rustle|de-?click|de-?wind|de-?buzz|(dialogue|voice).?isolat|dxrevive|clarity.?vx|\bns1\b|\bdns\b|unveil|\bhush\b/],
  ["eq", /\beq\b|equali[sz]/],
  ["dyn", /dynamics|compress|limit|\bcomp\b|glue|gate|expander/],
  ["delay", /delay|echo/],
  ["reverb", /reverb|verb\b|plate|\broom\b|\bhall\b|space/],
  ["filter", /filter|low.?pass|high.?pass|band.?pass|\bwah\b/],
  ["trem", /tremolo|auto.?pan/],
  ["mod", /chorus|flang|phaser|ensemble|modulation|vibrato|rotary|\bleslie\b/],
  ["crush", /crush|redux|decimat|down.?sampl|lo.?fi|bit.?reduc/],
  ["sat", /saturat|distort|overdrive|\bdrive\b|fuzz|clipper|\btape\b|\btube\b|waveshap|exciter/],
  // not CLAP's "stereo" feature, which only says how many channels
  ["width", /imager|widen|\bwidth\b|stereo.?(tool|enhanc|spread|shap|imag|field)|spatiali[sz]/],
];

/** The plug-in's kind from its own tags, then its name; null when neither says. */
export function kindOf(tags: string, name: string): Kind | null {
  const t = tags.toLowerCase();
  // A de-esser or de-noiser by name, though its tags only say "Dynamics" or "Restoration"
  for (const [k, re] of KIND_WORDS.slice(0, 2)) if (re.test(name.toLowerCase())) return k;
  for (const [k, re] of KIND_WORDS) if (re.test(t)) return k;
  const n = name.toLowerCase();
  for (const [k, re] of KIND_WORDS) if (re.test(n)) return k;
  return null;
}

/** A number and its unit from a plug-in's text: "1.2 kHz" → 1200 Hz, "-6 dB", "250 ms" → 0.25 s. */
export function parse(text: string, unit = ""): { x: number; u: string } | null {
  const m = text.replace("−", "-").replace(",", ".").match(/(-?\d+(?:\.\d+)?)\s*([a-zA-Z%:°]*)/);
  if (!m) return null;
  let x = Number(m[1]);
  let u = (m[2] || unit).toLowerCase();
  if (u === "k" || u === "khz") { x *= 1000; u = "hz"; }
  if (u === "ms") { x /= 1000; u = "s"; }
  if (u === "sec" || u === "secs") u = "s";
  return Number.isFinite(x) ? { x, u } : null;
}

const has = (p: PParam, re: RegExp) => re.test(p.name.toLowerCase());
const find = (ps: PParam[], re: RegExp, not?: RegExp) => ps.find((p) => has(p, re) && !(not && has(p, not))) ?? null;
/** A percentage: from the text when it says %, else the knob's position. */
const pct = (p: PParam | null, fallback: number) => {
  if (!p) return fallback;
  const r = parse(p.text, p.unit);
  return r && r.u === "%" ? r.x / 100 : p.v;
};
const seconds = (p: PParam | null) => {
  const r = p && parse(p.text, p.unit);
  return r && r.u === "s" ? r.x : null;
};
const db = (p: PParam | null) => {
  const r = p && parse(p.text, p.unit);
  return r && (r.u === "db" || r.u === "") ? r.x : null;
};

// ---------- EQ ----------

const FREQ = /freq|frequency|cutoff|cut-off|centre|center/;
const GAIN = /gain|boost|level/;
const Q = /\bq\b|bandwidth|\bbw\b|resonance|width/;
const TYPE = /type|shape|mode/;
const ON = /used|enabled|active|\bon\b|bypass/;
const OUT = /output|master|\bout\b|makeup/;
// Band words, longest first, and the band each one names.
const BAND_WORDS: [string, string][] = [["low mid", "low mid"], ["lo mid", "low mid"], ["high mid", "high mid"], ["hi mid", "high mid"],
  ["low", "low"], ["lo", "low"], ["mid", "mid"], ["high", "high"], ["hi", "high"]];

function bandKey(name: string): string | null {
  const n = name.toLowerCase();
  const num = n.match(/(?:band\s*|^|\s)(\d{1,2})(?:\s|$)/);
  if (num) return num[1];
  for (const [w, band] of BAND_WORDS) if (new RegExp(`(^|\\s)${w}(\\s|$)`).test(n)) return band;
  return null;
}

function shapeOf(text: string, key: string): Shape {
  const t = text.toLowerCase();
  if (/low\s*-?cut|high\s*-?pass|\bhp\b|hpf/.test(t)) return "lcut";
  if (/high\s*-?cut|low\s*-?pass|\blp\b|lpf/.test(t)) return "hcut";
  if (/low\s*-?shelf|\bls\b/.test(t)) return "lshelf";
  if (/high\s*-?shelf|\bhs\b/.test(t)) return "hshelf";
  if (/notch/.test(t)) return "notch";
  if (/bell|peak|parametric|band/.test(t)) return "bell";
  return key === "low" ? "lshelf" : key === "high" ? "hshelf" : "bell";
}

function eq(ps: PParam[], hint: string): Picture | null {
  const groups = new Map<string, PParam[]>();
  for (const p of ps) {
    if (has(p, OUT) && !has(p, FREQ)) continue;
    const k = bandKey(p.name) ?? "1";
    (groups.get(k) ?? groups.set(k, []).get(k)!).push(p);
  }
  const bands: Band[] = [];
  for (const [k, g] of groups) {
    const fp = find(g, FREQ);
    const f = fp && parse(fp.text, fp.unit);
    if (!fp || !f || f.x < 10 || f.x > 30000) continue;
    const gp = find(g, GAIN), qp = find(g, Q), tp = find(g, TYPE), op = find(g, ON);
    let q = 0.7;
    const qr = qp && parse(qp.text, qp.unit);
    if (qr) q = /oct|bandwidth|bw/.test(`${qr.u} ${qp!.name.toLowerCase()}`) ? 1 / (2 * Math.sinh((Math.LN2 / 2) * Math.max(0.05, qr.x))) : Math.max(0.1, qr.x);
    const on = !op ? true : has(op, /bypass/) ? op.v < 0.5 : op.v >= 0.5;
    // One band and no type parameter (a plain low-pass, say): the plug-in's name tells.
    const shape = shapeOf(tp?.text ?? (groups.size === 1 ? hint : ""), k);
    bands.push({ f: f.x, g: db(gp) ?? 0, q, shape, on, label: /^\d+$/.test(k) ? `Band ${k}` : k[0].toUpperCase() + k.slice(1),
      knobs: [fp, gp, qp, tp].filter((x): x is PParam => !!x) });
  }
  if (!bands.length) return null;
  bands.sort((a, b) => a.f - b.f);
  return { kind: "eq", bands, out: find(ps, OUT, FREQ), approx: false };
}

/** The curve's level in dB at f: a sum of simple band shapes, close to the real thing. */
export function eqAt(bands: Band[], f: number): number {
  let s = 0;
  for (const b of bands) {
    if (!b.on) continue;
    const o = Math.log2(f / b.f);
    if (b.shape === "bell") s += b.g * Math.exp(-o * o * b.q * 1.4);
    else if (b.shape === "notch") s += -24 * Math.exp(-o * o * b.q * 6);
    else if (b.shape === "lshelf") s += b.g / (1 + Math.exp(o * 3));
    else if (b.shape === "hshelf") s += b.g / (1 + Math.exp(-o * 3));
    else if (b.shape === "lcut") s += o < 0 ? Math.max(-30, o * 12) : 0;
    else if (b.shape === "hcut") s += o > 0 ? Math.max(-30, -o * 12) : 0;
  }
  return s;
}

// ---------- the rest ----------

function dyn(ps: PParam[], name: string): Picture | null {
  const thp = find(ps, /thresh/);
  const th = db(thp);
  if (thp === null || th === null) return null;
  const rp = find(ps, /ratio/);
  const r = rp && parse(rp.text, rp.unit);
  const at = find(ps, /attack/), re = find(ps, /release|recovery/), mk = find(ps, /makeup|output|out gain|gain/, /thresh/);
  // A gate opens above its threshold instead of squashing: no ratio, often a hold.
  const gate = /gate|expander/.test(name.toLowerCase()) || (!rp && !!find(ps, /\bhold\b|floor|\brange\b/));
  const hold = gate ? find(ps, /\bhold\b/) : null;
  return { kind: "dyn", th, ratio: r ? Math.max(1, r.x) : 4, approx: !r && !gate, gate,
    // what makeup adds after the squash, so out minus in can tell the squash apart
    mk: db(find(ps, /makeup|output|out gain/, /thresh/)) ?? 0,
    knobs: [thp, gate ? null : rp, at, hold ?? re, gate ? re : mk].filter((x): x is PParam => !!x).slice(0, 4) };
}

function delay(ps: PParam[]): Picture | null {
  const tp = find(ps, /time/, /pre|mix|feedback/) ?? find(ps, /delay|note|sync/, /pre|mix|feedback/);
  const fp = find(ps, /feedback|regen|repeat/);
  if (!tp) return null;
  const note = tp.text.match(/(\d+)\s*\/\s*(\d+)\s*([.dt]?)/i);
  const beats = note ? (4 * Number(note[1])) / Number(note[2]) * (/[.d]/i.test(note[3]) ? 1.5 : /t/i.test(note[3]) ? 2 / 3 : 1) : null;
  const s = beats === null ? seconds(tp) : null;
  if (beats === null && s === null) return null;
  const mp = find(ps, /mix|wet|dry/);
  const cut = find(ps, /high.?cut|low.?pass|lowpass|filter|tone|damp/);
  // No feedback parameter: one repeat, which is what such a delay does.
  return { kind: "delay", seconds: s, beats, fb: pct(fp, 0), mix: pct(mp, 0.5), approx: false,
    knobs: [tp, fp, cut, mp].filter((x): x is PParam => !!x) };
}

function reverb(ps: PParam[]): Picture | null {
  const dp = find(ps, /decay|rt60|reverb time|length|time/, /pre/);
  const sp = find(ps, /size|room/, /mix/);
  const d = seconds(dp);
  const decay = d ?? (sp ? 0.4 + pct(sp, 0.5) * 6 : null);
  if (decay === null) return null;
  const pp = find(ps, /pre.?delay|predelay/);
  const damp = find(ps, /damp|high.?cut|hf|bright/);
  const mp = find(ps, /mix|wet|dry/);
  return { kind: "reverb", decay, pre: seconds(pp) ?? 0, damp: pct(damp, 0.5), mix: pct(mp, 0.3), approx: true,
    knobs: [d !== null ? dp : sp, pp, damp, mp].filter((x): x is PParam => !!x) };
}

const notNull = (x: PParam | null): x is PParam => !!x;

function filterTypeOf(text: string): FilterType | null {
  const t = text.toLowerCase();
  if (/high\s*-?pass|\bhp|hpf|low\s*-?cut/.test(t)) return "hp";
  if (/band\s*-?pass|\bbp|bpf/.test(t)) return "bp";
  if (/notch|band\s*-?reject|\bbr\b/.test(t)) return "notch";
  if (/low\s*-?pass|\blp|lpf|high\s*-?cut/.test(t)) return "lp";
  return null;
}

function filter(ps: PParam[], name: string): Picture | null {
  const fp = find(ps, /cutoff|cut-off|freq/);
  const f = fp && parse(fp.text, fp.unit);
  if (!fp || !f || (f.u !== "hz" && f.u !== "") || f.x < 10 || f.x > 30000) return null;
  const rp = find(ps, /reso|\bq\b|emphasis|peak/);
  const r = rp && parse(rp.text, rp.unit);
  // Resonance in dB, %, 0..1 or a Q; 0.71 is none.
  const q = !r ? 0.71 : r.u === "db" ? 0.71 * Math.pow(10, r.x / 20) : r.u === "%" ? 0.71 + (r.x / 100) * 8
    : r.x <= 1 && !find(ps, /\bq\b/) ? 0.71 + r.x * 8 : r.x;
  const tp = find(ps, /type|mode|shape|response/);
  const type = filterTypeOf(tp?.text ?? "") ?? filterTypeOf(name) ?? "lp";
  const sp = find(ps, /slope|pole|order/);
  const st = `${sp?.text ?? ""} ${tp?.text ?? ""}`.match(/(6|12|18|24|36|48)\s*(db)?|([1-8])\s*-?\s*pole/i);
  const slope = !st ? 12 : st[3] ? 6 * Number(st[3]) : Number(st[1]);
  return { kind: "filter", f: f.x, q: Math.max(0.3, Math.min(20, q)), type, slope, approx: false,
    knobs: [fp, rp, tp ?? sp, find(ps, /drive|mix|wet|env|amount/)].filter(notNull) };
}

/** A filter's level in dB at f: 2-pole sections, the first with the resonance. */
export function filterAt(pic: { f: number; q: number; type: FilterType; slope: number }, f: number): number {
  const x = f / pic.f, n = Math.max(1, pic.slope / 12);
  const lp = (x: number, q: number) => -10 * Math.log10(Math.pow(1 - x * x, 2) + Math.pow(x / q, 2));
  const bp = (x: number) => -10 * Math.log10(1 + Math.pow(pic.q * (x - 1 / x), 2));
  let d = pic.type === "lp" ? lp(x, pic.q) + (n - 1) * lp(x, 0.71) : pic.type === "hp" ? lp(1 / x, pic.q) + (n - 1) * lp(1 / x, 0.71)
    : pic.type === "bp" ? bp(x) * n : -10 * Math.log10(1 + 1 / Math.max(1e-6, Math.pow(pic.q * (x - 1 / x), 2)));
  if (pic.slope === 6 && (pic.type === "lp" || pic.type === "hp")) d = -10 * Math.log10(1 + Math.pow(pic.type === "lp" ? x : 1 / x, 2));
  return Math.max(-60, d);
}

function sat(ps: PParam[], name: string): Picture | null {
  const dp = find(ps, /drive|saturat|distort|\bgain\b|amount|input|\bdrv\b/, /output|out gain|mix/);
  if (!dp) return null;
  const r = parse(dp.text, dp.unit);
  const drive = r && r.u === "db" ? r.x : r && r.u === "%" ? (r.x / 100) * 24 : dp.v * 24;
  const tp = find(ps, /type|mode|shape|character|style|curve/);
  return { kind: "sat", drive: Math.max(0, Math.min(48, drive)), hard: /hard|clip|fuzz|square/.test(`${tp?.text ?? ""} ${name}`.toLowerCase()),
    // the curve is a soft or hard clip at that drive, not this plug-in's own
    approx: true, knobs: [dp, tp, find(ps, /output|out gain|level/, /input/), find(ps, /mix|wet|dry/)].filter(notNull) };
}

/** A note value ("1/8", "1/4 D", "1/16T") in beats, or null. */
const noteBeats = (text: string) => {
  const m = text.match(/(\d+)\s*\/\s*(\d+)\s*([.dt]?)/i);
  return m ? (4 * Number(m[1])) / Number(m[2]) * (/[.d]/i.test(m[3]) ? 1.5 : /t/i.test(m[3]) ? 2 / 3 : 1) : null;
};

function lfo(ps: PParam[], what: "mod" | "trem", name: string): Picture | null {
  const rp = find(ps, /rate|speed|freq|lfo/, /mix|cutoff|sample/);
  if (!rp) return null;
  const beats = noteBeats(rp.text), r = beats === null ? parse(rp.text, rp.unit) : null;
  const hz = r && r.u === "hz" && r.x > 0 ? r.x : null;
  const dp = find(ps, /depth|amount|intensity|width/);
  return { kind: "lfo", what: what === "trem" && /pan/.test(name.toLowerCase()) ? "pan" : what, hz,
    // a rate without Hz or a note: drawn at a guessed speed, marked approx.
    beats, rate: rp.text, depth: pct(dp, 0.5), approx: hz === null && beats === null,
    knobs: [rp, dp, find(ps, /feedback|shape|wave|voices|stages/), find(ps, /mix|wet|dry/)].filter(notNull) };
}

function crush(ps: PParam[]): Picture | null {
  const bp = find(ps, /\bbits?\b|bit.?depth|resolution|crush/);
  const sp = find(ps, /down.?sampl|sample.?rate|\brate\b|\bsr\b|decimat|redux|freq/);
  const b = bp && parse(bp.text, bp.unit), r = sp && parse(sp.text, sp.unit);
  const bits = b && b.u !== "%" && b.x >= 1 && b.x <= 32 ? b.x : null;
  // in Hz, or a factor of the sample rate ("x4", "4")
  const hz = !r ? null : r.u === "hz" ? r.x : r.u === "" || r.u === "x" ? (r.x >= 1 && r.x <= 256 ? 48000 / r.x : null) : null;
  if (bits === null && hz === null) return null;
  return { kind: "crush", bits, hz, approx: false, knobs: [bp, sp, find(ps, /drive|gain/), find(ps, /mix|wet|dry/)].filter(notNull) };
}

function width(ps: PParam[]): Picture | null {
  const wp = find(ps, /width|stereo|spread|separation|image/, /band|freq|\bq\b|cross/);
  if (!wp) return null;
  const r = parse(wp.text, wp.unit);
  return { kind: "width", width: Math.max(0, Math.min(4, r && r.u === "%" ? r.x / 100 : wp.v * 2)), approx: !(r && r.u === "%"),
    knobs: [wp, find(ps, /mono|bass|low/, /width/), find(ps, /gain|output|level/), find(ps, /pan|balance/)].filter(notNull) };
}

/** A de-noiser: what it takes out is measured from the sound, so any one gets the picture. */
function denoise(ps: PParam[]): Picture {
  const ap = find(ps, /reduc|amount|strength|suppress|attenuat|de-?nois|noise.?(level|gain)/, /thresh|sensitiv/);
  const knobs = [ap, find(ps, /thresh|sensitiv/), find(ps, /ambien|room|reverb|keep|mix|wet|dry|blend/, /reduc/),
    find(ps, /output|out gain|\bgain\b|level/, /reduc|noise|thresh/)].filter(notNull);
  return { kind: "denoise", amount: ap ? `${shortName(ap.name)} ${ap.text}${ap.unit && !ap.text.includes(ap.unit) ? ` ${ap.unit}` : ""}` : null,
    approx: false, knobs: knobs.length ? knobs : ps.slice(0, 4) };
}

function deess(ps: PParam[], name: string): Picture {
  const fp = find(ps, /freq|split|cross|tune|focus|centre|center/);
  const f = fp && parse(fp.text, fp.unit);
  const plosive = /plos/.test(name.toLowerCase());
  const hz = f && (f.u === "hz" || f.u === "") && f.x >= 20 && f.x <= 20000 ? f.x : null;
  const at = hz ?? (plosive ? 150 : 6000);
  const tp = find(ps, /thresh|sensitiv|amount|intensity/);
  // it works from its frequency up (down, for plosives)
  return { kind: "deess", f: at, lo: plosive ? 20 : at / 1.4, hi: plosive ? at * 1.4 : 20000, th: db(tp), plosive, approx: hz === null,
    knobs: [tp, fp, find(ps, /range|reduction|depth|max/), find(ps, /mode|type|listen|output/, /freq/)].filter(notNull) };
}

/** A de-esser's squash, from the spectra: the most its band comes out below what went in. */
export function bandGr(pic: { lo: number; hi: number }, bi?: ArrayLike<number> | null, bo?: ArrayLike<number> | null): number | null {
  if (!bi || !bo) return null;
  let m = 0, any = false;
  for (let i = 0; i < BANDS; i++) {
    const f = 20 * Math.pow(1000, (i + 0.5) / BANDS);
    if (f < pic.lo || f > pic.hi || bi[i] < -70) continue;
    any = true; m = Math.min(m, bo[i] - bi[i]);
  }
  return any ? m : null;
}

const hzText = (f: number) => (f >= 1000 ? `${(f / 1000).toFixed(1)} kHz` : `${Math.round(f)} Hz`);

/** The picture for these parameters, or null to show knobs only. */
export function picture(kind: Kind | null, ps: PParam[], name = ""): Picture | null {
  const named = (re: RegExp) => ps.some((p) => re.test(p.name.toLowerCase()));
  // Without a kind, the parameters can still say it: a threshold is a compressor's.
  const k = kind ?? (named(/thresh/) && named(/ratio|attack/) ? "dyn" : named(/feedback/) && named(/time|delay/) ? "delay"
    : named(/pre.?delay|decay/) ? "reverb" : null);
  if (k === "eq") return eq(ps, name);
  if (k === "dyn") return dyn(ps, name);
  if (k === "delay") return delay(ps);
  if (k === "reverb") return reverb(ps);
  if (k === "filter") return filter(ps, name);
  if (k === "sat") return sat(ps, name);
  if (k === "mod" || k === "trem") return lfo(ps, k, name);
  if (k === "crush") return crush(ps);
  if (k === "width") return width(ps);
  if (k === "denoise") return denoise(ps);
  if (k === "deess") return deess(ps, name);
  return null;
}

// ---------- drawing ----------

export type Colors = { curve: string; grid: string; text: string; dot: string; disp: string; mark: string; gr?: string; open?: string };
/** What's playing through the device now (from the bridge's levels): the input in dB, and the squash in dB (0 or below).
 *  An EQ's spectrum: what comes out, per band (BANDS), and its curve measured from out minus in, null where unknown. */
export type Live = { inDb: number | null; gr: number | null; reported: boolean;
  bandsIn?: ArrayLike<number> | null; bandsOut?: ArrayLike<number> | null;
  spectrum?: ArrayLike<number> | null; curve?: ArrayLike<number | null> | null;
  /** What comes out in dB; the output's L/R correlation, -1..1; seconds played, for an LFO's dot. */
  outDb?: number | null; corr?: number | null; t?: number };
/** The bridge's spectrum bands (Spectrum::kBands): log-spaced, 20 Hz to 20 kHz. */
export const BANDS = 48;
/** An EQ with no picture from its parameters: drawn from what it measurably does. */
export const measuredEq = (): Picture => ({ kind: "eq", bands: [], out: null, approx: true, measured: true });
const GR_SPAN = 24; // dB the squash bar shows

/** Seconds between labelled grid lines, so labels sit at least `px` apart (Leo 2026-10-27: a 21 s tail crammed 1…23 s together). */
const secondsStep = (span: number, width: number, px = 34) =>
  [1, 2, 5, 10, 15, 30, 60, 120].find((st) => (st / span) * width >= px) ?? 120;

export function draw(g: CanvasRenderingContext2D, w: number, h: number, pic: Picture, sel: number, c: Colors, live?: Live) {
  g.clearRect(0, 0, w, h);
  g.lineWidth = 1;
  const vline = (x: number) => { g.strokeStyle = c.grid; g.beginPath(); g.moveTo(Math.round(x) + 0.5, 0); g.lineTo(Math.round(x) + 0.5, h); g.stroke(); };
  const label = (t: string, x: number) => { g.fillStyle = c.text; g.font = "10px -apple-system, system-ui, sans-serif"; g.fillText(t, x + 3, h - 3); };
  const corner = (t: string) => { g.fillStyle = c.text; g.font = "10px -apple-system, system-ui, sans-serif"; g.textAlign = "right"; g.fillText(t, w - 4, 11); g.textAlign = "left"; };
  const spectrum = () => {
    const sp = live?.spectrum;
    if (!sp) return;
    const SY = (d: number) => Math.max(1, h - ((d + 84) / 78) * h), bx = (i: number) => ((i + 0.5) / BANDS) * w;
    const area = new Path2D(); area.moveTo(0, h);
    for (let i = 0; i < BANDS; i++) area.lineTo(bx(i), SY(sp[i]));
    area.lineTo(w, h); area.closePath();
    g.fillStyle = c.text; g.globalAlpha = 0.2; g.fill(area); g.globalAlpha = 1;
  };
  const dot = (x: number, y: number, col = c.dot) => { g.fillStyle = col; g.beginPath(); g.arc(x, y, 3.5, 0, Math.PI * 2); g.fill(); };
  if (pic.kind === "eq") {
    const X = (f: number) => (Math.log(f / 20) / Math.log(1000)) * w, Y = (d: number) => h / 2 - (d / 18) * (h / 2 - 4);
    [100, 1000, 10000].forEach((f) => vline(X(f)));
    spectrum(); // what comes out, faint behind the curve, as in EQ Eight
    g.strokeStyle = c.grid; g.beginPath(); g.moveTo(0, Math.round(h / 2) + 0.5); g.lineTo(w, Math.round(h / 2) + 0.5); g.stroke();
    if (pic.measured) { // out minus in: what the EQ does, whatever its parameters are called
      const cv = live?.curve, line = new Path2D();
      let on = false;
      for (let i = 0; cv && i < BANDS; i++) {
        const d = cv[i];
        if (d === null) { on = false; continue; }
        const x = ((i + 0.5) / BANDS) * w, y = Y(Math.max(-18, Math.min(18, d)));
        if (on) line.lineTo(x, y); else line.moveTo(x, y);
        on = true;
      }
      g.strokeStyle = c.curve; g.lineWidth = 1.5; g.stroke(line);
      g.fillStyle = c.text; g.font = "10px -apple-system, system-ui, sans-serif";
      g.fillText(on || (cv && Array.from(cv).some((d) => d !== null)) ? "measured" : "play to measure", 4, 11);
      label("1k", X(1000)); label("10k", X(10000));
      return;
    }
    const line = new Path2D();
    for (let x = 0; x <= w; x += 1.5) { const y = Y(eqAt(pic.bands, 20 * Math.pow(1000, x / w))); if (x) line.lineTo(x, y); else line.moveTo(x, y); }
    const fill = new Path2D(line); fill.lineTo(w, h / 2); fill.lineTo(0, h / 2); fill.closePath();
    g.fillStyle = c.curve; g.globalAlpha = 0.15; g.fill(fill); g.globalAlpha = 1;
    g.strokeStyle = c.curve; g.lineWidth = 1.5; g.stroke(line);
    pic.bands.forEach((b, i) => {
      const x = X(b.f), y = b.shape === "lcut" || b.shape === "hcut" || b.shape === "notch" ? h / 2 : Y(eqAt(pic.bands, b.f));
      g.beginPath(); g.arc(x, y, i === sel ? 4.5 : 3.5, 0, Math.PI * 2);
      g.fillStyle = i === sel ? c.dot : c.disp; g.fill();
      g.strokeStyle = b.on ? c.dot : c.text; g.lineWidth = 1.5; g.stroke();
    });
    label("1k", X(1000)); label("10k", X(10000));
  } else if (pic.kind === "dyn") {
    const s = h - 6, ox = 3, oy = 3;
    const X = (d: number) => ox + ((d + 60) / 60) * s, Y = (d: number) => oy + s - ((d + 60) / 60) * s;
    const out = (i: number) => pic.gate ? (i < pic.th ? -60 + (i + 60) * 0.15 : i) : i < pic.th ? i : pic.th + (i - pic.th) / pic.ratio;
    g.strokeStyle = c.grid; g.strokeRect(ox + 0.5, oy + 0.5, s, s);
    g.setLineDash([2, 3]); g.beginPath(); g.moveTo(X(-60), Y(-60)); g.lineTo(X(0), Y(0)); g.stroke(); g.setLineDash([]);
    if (pic.gate) { // where it opens (Leo 2026-10-27 picked the line over a light)
      const x = Math.round(X(Math.max(-60, pic.th))) + 0.5;
      g.strokeStyle = c.text; g.globalAlpha = 0.5; g.beginPath(); g.moveTo(x, oy); g.lineTo(x, oy + s); g.stroke(); g.globalAlpha = 1;
    }
    g.strokeStyle = c.curve; g.lineWidth = 1.5; g.beginPath();
    for (let i = -60; i <= 0; i++) { if (i > -60) g.lineTo(X(i), Y(out(i))); else g.moveTo(X(i), Y(out(i))); }
    g.stroke();
    g.fillStyle = c.mark; g.beginPath(); g.arc(X(Math.max(-60, pic.th)), Y(out(Math.max(-60, pic.th))), 3, 0, Math.PI * 2); g.fill();
    if (live?.inDb != null && live.inDb > -60) { // where the signal sits right now
      const i = Math.min(0, live.inDb);
      // on a gate, green while it's open
      g.fillStyle = pic.gate && i >= pic.th ? c.open ?? c.dot : c.dot; g.beginPath(); g.arc(X(i), Y(out(i)), 3.5, 0, Math.PI * 2); g.fill();
    }
    g.fillStyle = c.text; g.font = "11px -apple-system, system-ui, sans-serif";
    const tx = ox + s + 10;
    g.fillText(pic.gate ? "Gate" : `${pic.ratio >= 20 ? "∞" : pic.ratio.toFixed(1)}:1`, tx, oy + 14);
    g.fillText(`${pic.th.toFixed(1).replace("-", "−")} dB`, tx, oy + 30);
    if (live && !pic.gate) { // the squash: a bar hanging from the top, as on Live's Compressor
      const bx = w - 9, gr = live.gr;
      g.fillStyle = c.disp; g.fillRect(bx, oy, 6, s);
      g.strokeStyle = c.grid; g.lineWidth = 1; g.strokeRect(bx + 0.5, oy + 0.5, 5, s - 1);
      for (const d of [6, 12, 18]) { const y = Math.round(oy + (d / GR_SPAN) * s) + 0.5; g.beginPath(); g.moveTo(bx - 3, y); g.lineTo(bx, y); g.stroke(); }
      if (gr !== null && gr < -0.05) { g.fillStyle = c.gr ?? c.mark; g.fillRect(bx + 1, oy + 1, 4, Math.min(s - 2, (-gr / GR_SPAN) * s)); }
      g.textAlign = "right"; g.fillStyle = c.text;
      g.fillText(live.reported ? "GR" : "GR ≈", bx - 6, oy + 44);
      g.fillStyle = c.dot;
      g.fillText(gr === null ? "—" : gr > -0.05 ? "0.0 dB" : `${gr.toFixed(1).replace("-", "−")} dB`, bx - 6, oy + 57);
      g.textAlign = "left";
    }
  } else if (pic.kind === "delay") {
    // Taps on a beat grid for a synced time, else on seconds; heights in dB.
    const step = pic.beats ?? pic.seconds ?? 0.5, span = pic.beats !== null ? 4 : Math.max(1, Math.ceil(step * 4));
    const X = (t: number) => 3 + (t / span) * (w - 6), base = h - 13, top = 4;
    const every = pic.beats !== null ? 1 : secondsStep(span, w - 6);
    for (let t = every; t < span; t += every) vline(X(t));
    g.fillStyle = c.dot; g.fillRect(X(0) - 1, top, 2, base - top);
    let a = pic.mix;
    for (let t = step; t <= span + 1e-6 && a > 0.004 && step > 0.01; t += step) {
      const bh = (base - top) * Math.max(0, 1 + (20 * Math.log10(a)) / 48);
      g.fillStyle = c.curve; g.fillRect(X(t) - 1.5, base - bh, 3, bh);
      a *= pic.fb * 0.95;
    }
    for (let t = every; t < span; t += every) label(pic.beats !== null ? (t === 1 ? "beat 2" : String(t + 1)) : `${t} s`, X(t));
  } else if (pic.kind === "reverb") {
    const span = Math.max(2, Math.ceil(pic.pre + pic.decay * 1.1)), X = (t: number) => 3 + (t / span) * (w - 6), base = h - 13, top = 4;
    const every = secondsStep(span, w - 6);
    for (let t = every; t < span; t += every) vline(X(t));
    g.fillStyle = c.dot; g.fillRect(X(0) - 1, top, 2, base - top);
    const tail = new Path2D(); tail.moveTo(X(pic.pre), base);
    for (let x = X(pic.pre); x <= w - 3; x += 2) {
      const t = ((x - 3) / (w - 6)) * span - pic.pre;
      tail.lineTo(x, base - (base - top) * Math.max(0, 1 - t / pic.decay) * (0.4 + 0.6 * pic.mix));
    }
    tail.lineTo(w - 3, base); tail.closePath();
    g.fillStyle = c.curve; g.globalAlpha = 0.15 + 0.25 * (1 - pic.damp); g.fill(tail); g.globalAlpha = 1;
    g.strokeStyle = c.curve; g.lineWidth = 1.5; g.stroke(tail);
    for (let t = every; t < span; t += every) label(`${t} s`, X(t));
  } else if (pic.kind === "filter") {
    // Its response over what comes out (Leo's pick F1), 0 dB a third down so a resonant peak shows.
    const X = (f: number) => (Math.log(f / 20) / Math.log(1000)) * w, Y = (d: number) => Math.max(2, h * 0.35 - (d / 36) * h * 0.65);
    [100, 1000, 10000].forEach((f) => vline(X(f)));
    spectrum();
    const line = new Path2D();
    for (let x = 0; x <= w; x += 1.5) { const y = Math.min(h + 2, Y(filterAt(pic, 20 * Math.pow(1000, x / w)))); if (x) line.lineTo(x, y); else line.moveTo(x, y); }
    const fill = new Path2D(line); fill.lineTo(w, h); fill.lineTo(0, h); fill.closePath();
    g.fillStyle = c.curve; g.globalAlpha = 0.15; g.fill(fill); g.globalAlpha = 1;
    g.strokeStyle = c.curve; g.lineWidth = 1.5; g.stroke(line);
    dot(X(pic.f), Math.min(h - 4, Y(filterAt(pic, pic.f))));
    label("1k", X(1000)); label("10k", X(10000));
    corner(`${FILTER_NAMES[pic.type]}${pic.type === "lp" || pic.type === "hp" ? ` ${pic.slope}` : ""}`);
  } else if (pic.kind === "sat") {
    // In against out (Leo's pick S1); the dot is where the signal's peaks sit now.
    const s = h - 6, ox = 3, oy = 3, k = Math.pow(10, pic.drive / 20);
    const X = (v: number) => ox + ((v + 1) / 2) * s, Y = (v: number) => oy + s - ((v + 1) / 2) * s;
    const bend = (v: number) => pic.hard ? Math.max(-1, Math.min(1, v * k)) : Math.tanh(v * k) / Math.tanh(Math.max(1, k));
    g.strokeStyle = c.grid; g.strokeRect(ox + 0.5, oy + 0.5, s, s);
    g.setLineDash([2, 3]); g.beginPath(); g.moveTo(X(-1), Y(-1)); g.lineTo(X(1), Y(1)); g.stroke(); g.setLineDash([]);
    const knee = Math.min(1, 1 / k); // past here it bends
    if (knee < 0.98) {
      g.fillStyle = c.gr ?? c.mark; g.globalAlpha = 0.12;
      g.fillRect(X(-1), oy, X(-knee) - X(-1), s); g.fillRect(X(knee), oy, X(1) - X(knee), s); g.globalAlpha = 1;
    }
    g.strokeStyle = c.curve; g.lineWidth = 1.5; g.beginPath();
    for (let i = 0; i <= 80; i++) { const v = -1 + i / 40; if (i) g.lineTo(X(v), Y(bend(v))); else g.moveTo(X(v), Y(bend(v))); }
    g.stroke();
    const tx = ox + s + 10;
    g.fillStyle = c.text; g.font = "11px -apple-system, system-ui, sans-serif";
    g.fillText(pic.hard ? "Hard clip" : "Soft clip", tx, oy + 14);
    g.fillText(`Drive ${pic.drive.toFixed(1)} dB`, tx, oy + 30);
    if (live?.inDb != null && live.inDb > -60) {
      const v = Math.min(1, Math.pow(10, live.inDb / 20));
      dot(X(v), Y(bend(v)), v > knee ? c.gr ?? c.mark : c.dot);
      if (live.outDb != null) { g.fillStyle = c.text; g.fillText(`Out ${live.outDb - live.inDb >= 0 ? "+" : "−"}${Math.abs(live.outDb - live.inDb).toFixed(1)} dB`, tx, oy + 46); }
    }
  } else if (pic.kind === "lfo") {
    // The LFO over a few seconds (Leo's pick M1); the dot runs along it while playing.
    const per = pic.hz ? 1 / pic.hz : pic.beats !== null ? (pic.beats * 60) / (pic.bpm ?? 120) : 1;
    const span = Math.min(8, Math.max(1, per * 2)), X = (t: number) => (t / span) * w;
    const every = secondsStep(span, w);
    for (let t = every; t < span; t += every) vline(X(t));
    const wave = (t: number) => Math.sin((t / per) * Math.PI * 2);
    const pan = pic.what === "pan", top = 16, bot = h - 6;
    // A tremolo dips from full level by its depth; an auto-pan swings L to R; a chorus or phaser swings around the middle.
    const Y = (t: number) => pic.what === "trem" ? top + (bot - top) * pic.depth * (0.5 - 0.5 * wave(t))
      : (top + bot) / 2 - wave(t) * ((bot - top) / 2) * (pan ? pic.depth : Math.max(0.15, pic.depth));
    if (!pan && pic.what !== "trem") { g.strokeStyle = c.grid; g.beginPath(); g.moveTo(0, Math.round((top + bot) / 2) + 0.5); g.lineTo(w, Math.round((top + bot) / 2) + 0.5); g.stroke(); }
    const x0 = pan ? 12 : 0;
    g.strokeStyle = c.curve; g.lineWidth = 1.5; g.beginPath();
    for (let x = x0; x <= w; x += 1.5) { const y = Y((x / w) * span); if (x > x0) g.lineTo(x, y); else g.moveTo(x, y); }
    g.stroke();
    if (pan) { g.fillStyle = c.text; g.font = "10px -apple-system, system-ui, sans-serif"; g.fillText("L", 2, top + 4); g.fillText("R", 2, bot + 2); }
    if (live?.t !== undefined) { const t = live.t % span; dot(Math.max(x0, X(t)), Y(t)); }
    corner(`${pic.hz ? `${pic.hz < 10 ? pic.hz.toFixed(2) : pic.hz.toFixed(1)} Hz` : pic.rate} · Depth ${Math.round(pic.depth * 100)}%`);
  } else if (pic.kind === "crush") {
    // A 1 kHz sine over 2 ms, and what's left of it: steps for the bits, holds for the rate.
    const mid = h / 2 + 4, amp = h / 2 - 12;
    g.strokeStyle = c.grid; g.beginPath(); g.moveTo(0, Math.round(mid) + 0.5); g.lineTo(w, Math.round(mid) + 0.5); g.stroke();
    const sine = (x: number) => Math.sin((x / w) * Math.PI * 4);
    g.strokeStyle = c.text; g.lineWidth = 1; g.beginPath();
    for (let x = 0; x <= w; x++) { const y = mid - sine(x) * amp; if (x) g.lineTo(x, y); else g.moveTo(x, y); }
    g.stroke();
    const step = pic.bits === null ? 0 : 2 / (Math.pow(2, Math.min(8, pic.bits)) - 1);
    const hold = pic.hz === null ? 1 : Math.max(1, (w / 0.002) / pic.hz);
    const q = (v: number) => (step ? -1 + Math.round((v + 1) / step) * step : v);
    g.strokeStyle = c.curve; g.lineWidth = 1.5; g.beginPath();
    for (let x = 0; x <= w; x += hold) { const y = mid - q(sine(x)) * amp; if (x) g.lineTo(x, y); else g.moveTo(x, y); g.lineTo(Math.min(w, x + hold), y); }
    g.stroke();
    const bits = pic.bits === null ? "" : `${Number.isInteger(pic.bits) ? pic.bits : pic.bits.toFixed(1)} bit${pic.bits === 1 ? "" : "s"}`;
    const rate = pic.hz === null ? "" : pic.hz >= 1000 ? `${(pic.hz / 1000).toFixed(1)} kHz` : `${Math.round(pic.hz)} Hz`;
    corner([bits, rate].filter(Boolean).join(" · "));
  } else if (pic.kind === "denoise") {
    // What comes out, and above it, shaded, what it took out (in minus out, averaged over a second).
    const X = (i: number) => ((i + 0.5) / BANDS) * w, SY = (d: number) => Math.max(1, h - ((d + 84) / 78) * h);
    const fx = (f: number) => (Math.log(f / 20) / Math.log(1000)) * w;
    [100, 1000, 10000].forEach((f) => vline(fx(f)));
    spectrum();
    const sp = live?.spectrum, cv = live?.curve;
    let most = 0;
    if (sp && cv) {
      const gone = new Path2D();
      for (let i = 0; i < BANDS; i++) {
        const d = cv[i];
        if (d === null || d > -0.5) continue;
        most = Math.min(most, d);
        const x0 = (i / BANDS) * w, x1 = ((i + 1) / BANDS) * w;
        gone.rect(x0, SY(sp[i] - d), x1 - x0, SY(sp[i]) - SY(sp[i] - d));
      }
      g.fillStyle = c.gr ?? c.mark; g.globalAlpha = 0.55; g.fill(gone); g.globalAlpha = 1;
      g.strokeStyle = c.gr ?? c.mark; g.lineWidth = 1; g.beginPath();
      let on = false;
      for (let i = 0; i < BANDS; i++) {
        const d = cv[i];
        if (d === null) { on = false; continue; }
        const y = SY(sp[i] - Math.min(0, d));
        if (on) g.lineTo(X(i), y); else g.moveTo(X(i), y);
        on = true;
      }
      g.stroke();
    }
    g.fillStyle = c.text; g.font = "10px -apple-system, system-ui, sans-serif";
    if (pic.amount) g.fillText(pic.amount, 4, 11);
    corner(sp ? (most < -0.5 ? `Removes up to ${Math.abs(most).toFixed(0)} dB` : "Removes nothing now") : "Play to see what it removes");
    label("1k", fx(1000)); label("10k", fx(10000));
  } else if (pic.kind === "deess") {
    // Its band over what comes out; the bar at the right is how much it squashes the band now.
    const bw = 6, pw = w - bw - 6;
    const X = (f: number) => (Math.log(f / 20) / Math.log(1000)) * pw;
    [100, 1000, 10000].forEach((f) => vline(X(f)));
    g.save(); g.beginPath(); g.rect(0, 0, pw, h); g.clip();
    spectrum();
    g.fillStyle = c.gr ?? c.mark; g.globalAlpha = 0.14; g.fillRect(X(pic.lo), 0, X(pic.hi) - X(pic.lo), h); g.globalAlpha = 1;
    g.restore();
    const fx = Math.round(X(pic.f)) + 0.5;
    g.strokeStyle = c.curve; g.lineWidth = 1.5; g.beginPath(); g.moveTo(fx, 14); g.lineTo(fx, h); g.stroke();
    dot(fx, 14);
    g.fillStyle = c.text; g.font = "10px -apple-system, system-ui, sans-serif";
    const tx = pic.f > 2000 ? 4 : fx + 8;
    g.fillText(`${pic.plosive ? "De-plosive" : "De-ess"} ${hzText(pic.f)}`, tx, 11);
    if (pic.th !== null) g.fillText(`Thresh ${pic.th.toFixed(1).replace("-", "−")} dB`, tx, 23);
    label("1k", X(1000));
    if (live) {
      const bx = w - bw - 3, gr = live.gr;
      g.fillStyle = c.disp; g.fillRect(bx, 3, bw, h - 6);
      g.strokeStyle = c.grid; g.lineWidth = 1; g.strokeRect(bx + 0.5, 3.5, bw - 1, h - 7);
      if (gr !== null && gr < -0.05) { g.fillStyle = c.gr ?? c.mark; g.fillRect(bx + 1, 4, bw - 2, Math.min(h - 8, (-gr / GR_SPAN) * (h - 6))); }
      g.fillStyle = c.dot;
      g.fillText(`${live.reported ? "GR" : "GR ≈"} ${gr === null || gr > -0.05 ? "0.0" : gr.toFixed(1).replace("-", "−")} dB`, tx, pic.th !== null ? 35 : 23);
    }
  } else {
    // The width as an arc (Leo's pick); the needle is the output's correlation: up-left mono, right wide or out of phase.
    const r = h - 14, cx = Math.min(w / 2 - 30, r + 6), cy = h - 6;
    g.strokeStyle = c.grid; g.lineWidth = 1; g.beginPath(); g.arc(cx, cy, r, Math.PI, 0); g.stroke();
    const spread = Math.min(Math.PI / 2, (Math.PI / 4) * pic.width);
    g.fillStyle = c.curve; g.globalAlpha = 0.18; g.beginPath(); g.moveTo(cx, cy); g.arc(cx, cy, r, -Math.PI / 2 - spread, -Math.PI / 2 + spread); g.closePath(); g.fill(); g.globalAlpha = 1;
    g.strokeStyle = c.curve; g.lineWidth = 1.5; g.beginPath(); g.arc(cx, cy, r, -Math.PI / 2 - spread, -Math.PI / 2 + spread); g.stroke();
    const corr = live?.corr ?? null;
    if (corr !== null) {
      const a = Math.PI + (1 - (corr + 1) / 2) * Math.PI;
      g.strokeStyle = corr < 0 ? c.gr ?? c.dot : c.dot; g.lineWidth = 1.5;
      g.beginPath(); g.moveTo(cx, cy); g.lineTo(cx + Math.cos(a) * (r - 4), cy + Math.sin(a) * (r - 4)); g.stroke();
    }
    g.fillStyle = c.text; g.font = "10px -apple-system, system-ui, sans-serif";
    g.fillText("mono", cx - r, cy + 4 > h ? h - 1 : cy + 4); g.textAlign = "right"; g.fillText("wide", cx + r, cy + 4 > h ? h - 1 : cy + 4); g.textAlign = "left";
    const tx = cx + r + 12;
    g.font = "11px -apple-system, system-ui, sans-serif";
    g.fillText(`Width ${Math.round(pic.width * 100)}%`, tx, 16);
    g.fillText("Correlation", tx, 34);
    g.fillStyle = c.dot;
    g.fillText(corr === null ? "—" : `${corr >= 0 ? "+" : "−"}${Math.abs(corr).toFixed(2)}`, tx, 48);
  }
}

const FILTER_NAMES: Record<FilterType, string> = { lp: "Low-pass", hp: "High-pass", bp: "Band-pass", notch: "Notch" };

const SHORT: [RegExp, string][] = [[/frequency|freq\b/, "Freq"], [/threshold/, "Thresh"], [/feedback/, "Fdbk"], [/pre.?delay/, "Pre-dly"],
  [/damping/, "Damp"], [/high.?cut/, "Hi Cut"], [/low.?cut/, "Lo Cut"], [/bandwidth/, "Width"], [/makeup/, "Makeup"], [/output|master/, "Output"],
  [/decay/, "Decay"], [/dry.?\/?.?wet|\bmix\b/, "Mix"], [/resonance/, "Res"], [/cutoff/, "Cutoff"],
  [/sensitiv/, "Sens"], [/reduction/, "Reduce"], [/ambien/, "Ambience"]];
/** A knob's label on a picture device: Live-short, without the band ("Band 2 Frequency" → "Freq"). */
export function shortName(name: string): string {
  const n = name.toLowerCase();
  for (const [re, s] of SHORT) if (re.test(n)) return s;
  return name.replace(/^band\s*\d+\s*/i, "").replace(/\s*\d+$/, "") || name;
}

/** A short description for screen readers. */
export function describe(pic: Picture, sel: number): string {
  if (pic.kind === "eq") {
    if (pic.measured) return "EQ curve, measured from the sound going in and out";
    const b = pic.bands[sel];
    return `EQ curve, ${pic.bands.length} band${pic.bands.length === 1 ? "" : "s"}${b ? `; ${b.label}: ${b.g.toFixed(1)} dB at ${Math.round(b.f)} Hz` : ""}`;
  }
  if (pic.kind === "dyn") return pic.gate ? `Gate: threshold ${pic.th.toFixed(1)} dB` : `Compressor curve: threshold ${pic.th.toFixed(1)} dB, ratio ${pic.ratio.toFixed(1)} to 1`;
  if (pic.kind === "delay") return `Delay repeats, feedback ${Math.round(pic.fb * 100)}%`;
  if (pic.kind === "filter") return `${FILTER_NAMES[pic.type]} filter at ${Math.round(pic.f)} Hz`;
  if (pic.kind === "sat") return `Saturation curve, drive ${pic.drive.toFixed(1)} dB`;
  if (pic.kind === "lfo") return `${pic.what === "trem" ? "Tremolo" : pic.what === "pan" ? "Auto-pan" : "Modulation"}: rate ${pic.hz ? `${pic.hz.toFixed(2)} Hz` : pic.rate}, depth ${Math.round(pic.depth * 100)}%`;
  if (pic.kind === "crush") return `Bitcrusher${pic.bits !== null ? `, ${pic.bits} bits` : ""}${pic.hz !== null ? `, ${Math.round(pic.hz)} Hz` : ""}`;
  if (pic.kind === "width") return `Stereo width ${Math.round(pic.width * 100)}%`;
  if (pic.kind === "denoise") return "De-noiser: what it removes, measured from the sound going in and out";
  if (pic.kind === "deess") return `${pic.plosive ? "De-plosive" : "De-esser"} at ${hzText(pic.f)}${pic.th !== null ? `, threshold ${pic.th.toFixed(1)} dB` : ""}`;
  return `Reverb tail, about ${pic.decay.toFixed(1)} s`;
}
