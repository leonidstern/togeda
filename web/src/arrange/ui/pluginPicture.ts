// Pictures for well-known kinds of plug-in on Track View's devices (Leo
// 2026-10-27, mockup https://claude.ai/artifact/PQRDsH43JzHXEyAnH2vyPA): an
// EQ curve, a compressor's curve, delay taps and a reverb tail. Our own
// drawings, never a vendor's look. The kind comes from what the plug-in says
// it is (VST3 sub-categories, CLAP features, AU tags), else its name, else its
// parameter names; values come from the plug-in's own text ("1.2 kHz",
// "-12.0 dB"), so they read the same as in its window. When a picture needs a
// parameter that isn't there, there's no picture: the device keeps its knobs.

export type Kind = "eq" | "dyn" | "delay" | "reverb";
/** What the picture reads: a parameter's name, text, unit and 0..1 value. */
export type PParam = { i: number; id: string; name: string; unit: string; text: string; v: number; steps: number; def?: number };

export type Shape = "bell" | "lshelf" | "hshelf" | "lcut" | "hcut" | "notch";
export type Band = { f: number; g: number; q: number; shape: Shape; on: boolean; label: string; knobs: PParam[] };
export type Picture =
  | { kind: "eq"; bands: Band[]; out: PParam | null; approx: boolean; measured?: boolean }
  | { kind: "dyn"; th: number; ratio: number; approx: boolean; knobs: PParam[]; gate: boolean; mk: number }
  | { kind: "delay"; seconds: number | null; beats: number | null; fb: number; mix: number; approx: boolean; knobs: PParam[] }
  | { kind: "reverb"; decay: number; pre: number; damp: number; mix: number; approx: boolean; knobs: PParam[] };

const KIND_WORDS: [Kind, RegExp][] = [
  ["eq", /\beq\b|equali[sz]|\bfilter\b/],
  ["dyn", /dynamics|compress|limit|\bcomp\b|glue|gate|expander/],
  ["delay", /delay|echo/],
  ["reverb", /reverb|verb\b|plate|\broom\b|\bhall\b|space/],
];

/** The plug-in's kind from its own tags, then its name; null when neither says. */
export function kindOf(tags: string, name: string): Kind | null {
  const t = tags.toLowerCase();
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
  return null;
}

// ---------- drawing ----------

export type Colors = { curve: string; grid: string; text: string; dot: string; disp: string; mark: string; gr?: string; open?: string };
/** What's playing through the device now (from the bridge's levels): the input in dB, and the squash in dB (0 or below).
 *  An EQ's spectrum: what comes out, per band (BANDS), and its curve measured from out minus in, null where unknown. */
export type Live = { inDb: number | null; gr: number | null; reported: boolean;
  bandsIn?: ArrayLike<number> | null; bandsOut?: ArrayLike<number> | null;
  spectrum?: ArrayLike<number> | null; curve?: ArrayLike<number | null> | null };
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
  if (pic.kind === "eq") {
    const X = (f: number) => (Math.log(f / 20) / Math.log(1000)) * w, Y = (d: number) => h / 2 - (d / 18) * (h / 2 - 4);
    [100, 1000, 10000].forEach((f) => vline(X(f)));
    const sp = live?.spectrum;
    if (sp) { // what comes out, faint behind the curve, as in EQ Eight
      const SY = (d: number) => Math.max(1, h - ((d + 84) / 78) * h), bx = (i: number) => ((i + 0.5) / BANDS) * w;
      const area = new Path2D(); area.moveTo(0, h);
      for (let i = 0; i < BANDS; i++) area.lineTo(bx(i), SY(sp[i]));
      area.lineTo(w, h); area.closePath();
      g.fillStyle = c.text; g.globalAlpha = 0.2; g.fill(area); g.globalAlpha = 1;
    }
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
  } else {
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
  }
}

const SHORT: [RegExp, string][] = [[/frequency|freq\b/, "Freq"], [/threshold/, "Thresh"], [/feedback/, "Fdbk"], [/pre.?delay/, "Pre-dly"],
  [/damping/, "Damp"], [/high.?cut/, "Hi Cut"], [/low.?cut/, "Lo Cut"], [/bandwidth/, "Width"], [/makeup/, "Makeup"], [/output|master/, "Output"],
  [/decay/, "Decay"], [/dry.?\/?.?wet|\bmix\b/, "Mix"]];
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
  if (pic.kind === "delay") return `Delay repeats, feedback ${Math.round(pic.fb * 100)} %`;
  return `Reverb tail, about ${pic.decay.toFixed(1)} s`;
}
