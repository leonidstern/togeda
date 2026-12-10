//! The picture on a plug-in's card (web ui/pluginPicture.ts, one for one): our own drawing of what a well-known kind of
//! plug-in does: an EQ curve, a compressor's or gate's curve, delay taps, a reverb tail, a filter's response, a
//! saturator's curve, a modulation, tremolo or auto-pan LFO, a bitcrusher's steps, a stereo width arc, a de-noiser's and
//! a de-esser's band. The kind comes from the plug-in's tags, then its name, then its parameter names; values come from
//! the plug-in's own text ("1.2 kHz", "-12.0 dB") so they read as in its window. When a picture needs a parameter that
//! isn't there, there's no picture and the card keeps its knobs. Configure can pick another kind, or "none".
//!
//! `draw` turns a picture into shapes and words in the card's box (`Mark`s), so the app only paints them and the
//! drawing is tested here.
use applink::msg::Param;
use regex::Regex;
use std::sync::LazyLock;

/// The kinds that have a picture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind { Eq, Dyn, Delay, Reverb, Filter, Trem, Mod, Crush, Sat, Width, Denoise, Deess }

/// Configure's list (TrackView.tsx KIND_LABEL): the saved word and what the menu says.
pub const KINDS: [(Kind, &str, &str); 12] = [
    (Kind::Eq, "eq", "EQ"), (Kind::Dyn, "dyn", "Compressor / gate"), (Kind::Delay, "delay", "Delay"), (Kind::Reverb, "reverb", "Reverb"),
    (Kind::Filter, "filter", "Filter"), (Kind::Sat, "sat", "Saturation"), (Kind::Mod, "mod", "Chorus / flanger / phaser"),
    (Kind::Trem, "trem", "Tremolo / auto-pan"), (Kind::Crush, "crush", "Bitcrusher"), (Kind::Width, "width", "Stereo width"),
    (Kind::Denoise, "denoise", "De-noise"), (Kind::Deess, "deess", "De-esser / de-plosive"),
];

impl Kind {
    pub fn word(self) -> &'static str { KINDS.iter().find(|k| k.0 == self).map_or("", |k| k.1) }
    pub fn label(self) -> &'static str { KINDS.iter().find(|k| k.0 == self).map_or("", |k| k.2) }
    pub fn from_word(w: &str) -> Option<Kind> { KINDS.iter().find(|k| k.1 == w).map(|k| k.0) }
}

fn re(s: &str) -> Regex { Regex::new(s).expect("picture regex") }

static KIND_WORDS: LazyLock<Vec<(Kind, Regex)>> = LazyLock::new(|| vec![
    // dialogue tools for TV and film (Leo 2026-10-28): before the dynamics, which their tags often say
    (Kind::Deess, re(r"de-?ess|sibilan|de-?plos|plosive|\bpro-?ds\b")),
    (Kind::Denoise, re(r"de-?nois|noise.?(reduc|remov|suppress)|restoration|de-?reverb|de-?hum|de-?rustle|de-?click|de-?wind|de-?buzz|(dialogue|voice).?isolat|dxrevive|clarity.?vx|\bns1\b|\bdns\b|unveil|\bhush\b")),
    (Kind::Eq, re(r"\beq\b|equali[sz]")),
    (Kind::Dyn, re(r"dynamics|compress|limit|\bcomp\b|glue|gate|expander")),
    (Kind::Delay, re(r"delay|echo")),
    (Kind::Reverb, re(r"reverb|verb\b|plate|\broom\b|\bhall\b|space")),
    (Kind::Filter, re(r"filter|low.?pass|high.?pass|band.?pass|\bwah\b")),
    (Kind::Trem, re(r"tremolo|auto.?pan")),
    (Kind::Mod, re(r"chorus|flang|phaser|ensemble|modulation|vibrato|rotary|\bleslie\b")),
    (Kind::Crush, re(r"crush|redux|decimat|down.?sampl|lo.?fi|bit.?reduc")),
    (Kind::Sat, re(r"saturat|distort|overdrive|\bdrive\b|fuzz|clipper|\btape\b|\btube\b|waveshap|exciter")),
    // not CLAP's "stereo" feature, which only says how many channels
    (Kind::Width, re(r"imager|widen|\bwidth\b|stereo.?(tool|enhanc|spread|shap|imag|field)|spatiali[sz]")),
]);

/// The plug-in's kind from its own tags, then its name; None when neither says.
pub fn kind_of(tags: &str, name: &str) -> Option<Kind> {
    let (t, n) = (tags.to_lowercase(), name.to_lowercase());
    // A de-esser or de-noiser by name, though its tags only say "Dynamics" or "Restoration"
    for (k, r) in KIND_WORDS.iter().take(2) { if r.is_match(&n) { return Some(*k); } }
    for (k, r) in KIND_WORDS.iter() { if r.is_match(&t) { return Some(*k); } }
    for (k, r) in KIND_WORDS.iter() { if r.is_match(&n) { return Some(*k); } }
    None
}

static NUM: LazyLock<Regex> = LazyLock::new(|| re(r"(-?\d+(?:\.\d+)?)\s*([a-zA-Z%:°]*)"));

/// A number and its unit from a plug-in's text: "1.2 kHz" is 1200 Hz, "-6 dB", "250 ms" is 0.25 s.
pub fn parse(text: &str, unit: &str) -> Option<(f64, String)> {
    let t = text.replacen('−', "-", 1).replacen(',', ".", 1);
    let m = NUM.captures(&t)?;
    let mut x: f64 = m[1].parse().ok()?;
    let w = m.get(2).map_or("", |m| m.as_str());
    let mut u = if w.is_empty() { unit.to_lowercase() } else { w.to_lowercase() };
    if u == "k" || u == "khz" { x *= 1000.0; u = "hz".into(); }
    if u == "ms" { x /= 1000.0; u = "s".into(); }
    if u == "sec" || u == "secs" { u = "s".into(); }
    x.is_finite().then_some((x, u))
}

fn has(p: &Param, r: &Regex) -> bool { r.is_match(&p.name.to_lowercase()) }
fn find<'a>(ps: &'a [Param], r: &str, not: Option<&str>) -> Option<&'a Param> {
    let (r, not) = (re(r), not.map(re));
    ps.iter().find(|p| has(p, &r) && !not.as_ref().is_some_and(|n| has(p, n)))
}
/// A percentage: from the text when it says %, else the knob's position.
fn pct(p: Option<&Param>, fallback: f64) -> f64 {
    let Some(p) = p else { return fallback };
    match parse(&p.text, &p.unit) { Some((x, u)) if u == "%" => x / 100.0, _ => p.v }
}
fn seconds(p: Option<&Param>) -> Option<f64> { let (x, u) = parse(&p?.text, &p?.unit)?; (u == "s").then_some(x) }
fn db(p: Option<&Param>) -> Option<f64> { let (x, u) = parse(&p?.text, &p?.unit)?; (u == "db" || u.is_empty()).then_some(x) }
fn some(v: &[Option<&Param>]) -> Vec<Param> { v.iter().flatten().map(|p| (*p).clone()).collect() }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape { Bell, LShelf, HShelf, LCut, HCut, Notch }
impl Shape {
    pub fn label(self) -> &'static str {
        match self { Shape::Bell => "Bell", Shape::LShelf => "Low Shelf", Shape::HShelf => "High Shelf", Shape::LCut => "Low Cut", Shape::HCut => "High Cut", Shape::Notch => "Notch" }
    }
}
#[derive(Clone, Debug, PartialEq)]
pub struct Band { pub f: f64, pub g: f64, pub q: f64, pub shape: Shape, pub on: bool, pub label: String, pub knobs: Vec<Param> }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FilterType { Lp, Hp, Bp, Notch }
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lfo { Mod, Trem, Pan }

#[derive(Clone, Debug, PartialEq)]
pub enum Picture {
    Eq { bands: Vec<Band>, out: Option<Param>, approx: bool, measured: bool },
    Dyn { th: f64, ratio: f64, approx: bool, knobs: Vec<Param>, gate: bool, mk: f64 },
    Delay { seconds: Option<f64>, beats: Option<f64>, fb: f64, mix: f64, knobs: Vec<Param> },
    Reverb { decay: f64, pre: f64, damp: f64, mix: f64, knobs: Vec<Param> },
    Filter { f: f64, q: f64, ty: FilterType, slope: f64, knobs: Vec<Param> },
    Sat { drive: f64, hard: bool, knobs: Vec<Param> },
    Lfo { what: Lfo, hz: Option<f64>, beats: Option<f64>, rate: String, depth: f64, approx: bool, knobs: Vec<Param>, bpm: f64 },
    Crush { bits: Option<f64>, hz: Option<f64>, knobs: Vec<Param> },
    Width { width: f64, approx: bool, knobs: Vec<Param> },
    Denoise { amount: Option<String>, knobs: Vec<Param> },
    Deess { f: f64, lo: f64, hi: f64, th: Option<f64>, plosive: bool, approx: bool, knobs: Vec<Param> },
}

impl Picture {
    /// The "approx." chip: the picture is a sketch from the plug-in's settings.
    pub fn approx(&self) -> bool {
        match self {
            Picture::Eq { approx, .. } | Picture::Dyn { approx, .. } | Picture::Lfo { approx, .. } | Picture::Width { approx, .. } | Picture::Deess { approx, .. } => *approx,
            Picture::Reverb { .. } | Picture::Sat { .. } => true,
            _ => false,
        }
    }
    /// Its four main knobs (an EQ's are its picked band's, `knobs_for`).
    pub fn knobs(&self) -> &[Param] {
        match self {
            Picture::Eq { .. } => &[],
            Picture::Dyn { knobs, .. } | Picture::Delay { knobs, .. } | Picture::Reverb { knobs, .. } | Picture::Filter { knobs, .. }
            | Picture::Sat { knobs, .. } | Picture::Lfo { knobs, .. } | Picture::Crush { knobs, .. } | Picture::Width { knobs, .. }
            | Picture::Denoise { knobs, .. } | Picture::Deess { knobs, .. } => knobs,
        }
    }
    /// The kind Configure names it by (an LFO is a modulation or a tremolo).
    pub fn kind(&self) -> Kind {
        match self {
            Picture::Eq { .. } => Kind::Eq, Picture::Dyn { .. } => Kind::Dyn, Picture::Delay { .. } => Kind::Delay, Picture::Reverb { .. } => Kind::Reverb,
            Picture::Filter { .. } => Kind::Filter, Picture::Sat { .. } => Kind::Sat, Picture::Lfo { what: Lfo::Mod, .. } => Kind::Mod,
            Picture::Lfo { .. } => Kind::Trem, Picture::Crush { .. } => Kind::Crush, Picture::Width { .. } => Kind::Width,
            Picture::Denoise { .. } => Kind::Denoise, Picture::Deess { .. } => Kind::Deess,
        }
    }
}

/// An EQ with no picture from its parameters: drawn from what it measurably does.
pub fn measured_eq() -> Picture { Picture::Eq { bands: vec![], out: None, approx: true, measured: true } }

// ---------- EQ ----------

const FREQ: &str = r"freq|frequency|cutoff|cut-off|centre|center";
const GAIN: &str = r"gain|boost|level";
const Q: &str = r"\bq\b|bandwidth|\bbw\b|resonance|width";
const TYPE: &str = r"type|shape|mode";
const ON: &str = r"used|enabled|active|\bon\b|bypass";
const OUT: &str = r"output|master|\bout\b|makeup";
const BAND_WORDS: [(&str, &str); 9] = [("low mid", "low mid"), ("lo mid", "low mid"), ("high mid", "high mid"), ("hi mid", "high mid"),
    ("low", "low"), ("lo", "low"), ("mid", "mid"), ("high", "high"), ("hi", "high")];
static BAND_NUM: LazyLock<Regex> = LazyLock::new(|| re(r"(?:band\s*|^|\s)(\d{1,2})(?:\s|$)"));
static BAND_W: LazyLock<Vec<(Regex, &'static str)>> = LazyLock::new(|| BAND_WORDS.iter().map(|(w, b)| (re(&format!(r"(^|\s){w}(\s|$)")), *b)).collect());

fn band_key(name: &str) -> Option<String> {
    let n = name.to_lowercase();
    if let Some(m) = BAND_NUM.captures(&n) { return Some(m[1].to_string()); }
    BAND_W.iter().find(|(r, _)| r.is_match(&n)).map(|(_, b)| b.to_string())
}

fn shape_of(text: &str, key: &str) -> Shape {
    let t = text.to_lowercase();
    let m = |s: &str| re(s).is_match(&t);
    if m(r"low\s*-?cut|high\s*-?pass|\bhp\b|hpf") { Shape::LCut }
    else if m(r"high\s*-?cut|low\s*-?pass|\blp\b|lpf") { Shape::HCut }
    else if m(r"low\s*-?shelf|\bls\b") { Shape::LShelf }
    else if m(r"high\s*-?shelf|\bhs\b") { Shape::HShelf }
    else if m(r"notch") { Shape::Notch }
    else if m(r"bell|peak|parametric|band") { Shape::Bell }
    else if key == "low" { Shape::LShelf } else if key == "high" { Shape::HShelf } else { Shape::Bell }
}

fn eq(ps: &[Param], hint: &str) -> Option<Picture> {
    let (out_r, freq_r) = (re(OUT), re(FREQ));
    let mut groups: Vec<(String, Vec<Param>)> = vec![];
    for p in ps {
        if has(p, &out_r) && !has(p, &freq_r) { continue; }
        let k = band_key(&p.name).unwrap_or_else(|| "1".into());
        match groups.iter_mut().find(|g| g.0 == k) { Some(g) => g.1.push(p.clone()), None => groups.push((k, vec![p.clone()])) }
    }
    let one = groups.len() == 1;
    let mut bands = vec![];
    for (k, g) in &groups {
        let Some(fp) = find(g, FREQ, None) else { continue };
        let Some((f, _)) = parse(&fp.text, &fp.unit) else { continue };
        if !(10.0..=30000.0).contains(&f) { continue; }
        let (gp, qp, tp, op) = (find(g, GAIN, None), find(g, Q, None), find(g, TYPE, None), find(g, ON, None));
        let q = match qp.and_then(|q| parse(&q.text, &q.unit).map(|r| (q, r))) {
            Some((qp, (x, u))) if re(r"oct|bandwidth|bw").is_match(&format!("{u} {}", qp.name.to_lowercase())) => 1.0 / (2.0 * ((std::f64::consts::LN_2 / 2.0) * x.max(0.05)).sinh()),
            Some((_, (x, _))) => x.max(0.1),
            None => 0.7,
        };
        let on = match op { None => true, Some(o) if has(o, &re("bypass")) => o.v < 0.5, Some(o) => o.v >= 0.5 };
        let shape = shape_of(tp.map(|t| t.text.as_str()).unwrap_or(if one { hint } else { "" }), k);
        let label = if k.chars().all(|c| c.is_ascii_digit()) { format!("Band {k}") } else { let mut c = k.chars(); c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default() };
        bands.push(Band { f, g: db(gp).unwrap_or(0.0), q, shape, on, label, knobs: some(&[Some(fp), gp, qp, tp]) });
    }
    if bands.is_empty() { return None; }
    bands.sort_by(|a, b| a.f.total_cmp(&b.f));
    Some(Picture::Eq { bands, out: find(ps, OUT, Some(FREQ)).cloned(), approx: false, measured: false })
}

/// The curve's level in dB at f: a sum of simple band shapes, close to the real thing.
pub fn eq_at(bands: &[Band], f: f64) -> f64 {
    bands.iter().filter(|b| b.on).map(|b| {
        let o = (f / b.f).log2();
        match b.shape {
            Shape::Bell => b.g * (-o * o * b.q * 1.4).exp(),
            Shape::Notch => -24.0 * (-o * o * b.q * 6.0).exp(),
            Shape::LShelf => b.g / (1.0 + (o * 3.0).exp()),
            Shape::HShelf => b.g / (1.0 + (-o * 3.0).exp()),
            Shape::LCut => if o < 0.0 { (o * 12.0).max(-30.0) } else { 0.0 },
            Shape::HCut => if o > 0.0 { (-o * 12.0).max(-30.0) } else { 0.0 },
        }
    }).sum()
}

/// The band an EQ opens on: the one doing the most.
pub fn loudest(bands: &[Band]) -> usize {
    bands.iter().enumerate().fold(0, |best, (i, b)| if b.g.abs() > bands[best].g.abs() { i } else { best })
}

// ---------- the rest ----------

fn dyn_(ps: &[Param], name: &str) -> Option<Picture> {
    let thp = find(ps, "thresh", None)?;
    let th = db(Some(thp))?;
    let rp = find(ps, "ratio", None);
    let r = rp.and_then(|p| parse(&p.text, &p.unit));
    let (at, rel, mk) = (find(ps, "attack", None), find(ps, r"release|recovery", None), find(ps, r"makeup|output|out gain|gain", Some("thresh")));
    // A gate opens above its threshold instead of squashing: no ratio, often a hold.
    let gate = re(r"gate|expander").is_match(&name.to_lowercase()) || (rp.is_none() && find(ps, r"\bhold\b|floor|\brange\b", None).is_some());
    let hold = if gate { find(ps, r"\bhold\b", None) } else { None };
    let mut knobs = some(&[Some(thp), if gate { None } else { rp }, at, hold.or(rel), if gate { rel } else { mk }]);
    knobs.truncate(4);
    Some(Picture::Dyn { th, ratio: r.as_ref().map_or(4.0, |r| r.0.max(1.0)), approx: r.is_none() && !gate, gate,
        mk: db(find(ps, r"makeup|output|out gain", Some("thresh"))).unwrap_or(0.0), knobs })
}

static NOTE: LazyLock<Regex> = LazyLock::new(|| re(r"(?i)(\d+)\s*/\s*(\d+)\s*([.dt]?)"));
/// A note value ("1/8", "1/4 D", "1/16T") in beats, or None.
fn note_beats(text: &str) -> Option<f64> {
    let m = NOTE.captures(text)?;
    let (a, b): (f64, f64) = (m[1].parse().ok()?, m[2].parse().ok()?);
    let dot = m[3].to_lowercase();
    Some(4.0 * a / b * if dot == "." || dot == "d" { 1.5 } else if dot == "t" { 2.0 / 3.0 } else { 1.0 })
}

fn delay(ps: &[Param]) -> Option<Picture> {
    let tp = find(ps, "time", Some(r"pre|mix|feedback")).or_else(|| find(ps, r"delay|note|sync", Some(r"pre|mix|feedback")))?;
    let fp = find(ps, r"feedback|regen|repeat", None);
    let beats = note_beats(&tp.text);
    let s = if beats.is_none() { seconds(Some(tp)) } else { None };
    if beats.is_none() && s.is_none() { return None; }
    let mp = find(ps, r"mix|wet|dry", None);
    let cut = find(ps, r"high.?cut|low.?pass|lowpass|filter|tone|damp", None);
    // No feedback parameter: one repeat, which is what such a delay does.
    Some(Picture::Delay { seconds: s, beats, fb: pct(fp, 0.0), mix: pct(mp, 0.5), knobs: some(&[Some(tp), fp, cut, mp]) })
}

fn reverb(ps: &[Param]) -> Option<Picture> {
    let dp = find(ps, r"decay|rt60|reverb time|length|time", Some("pre"));
    let sp = find(ps, r"size|room", Some("mix"));
    let d = seconds(dp);
    let decay = d.or_else(|| sp.map(|s| 0.4 + pct(Some(s), 0.5) * 6.0))?;
    let pp = find(ps, r"pre.?delay|predelay", None);
    let damp = find(ps, r"damp|high.?cut|hf|bright", None);
    let mp = find(ps, r"mix|wet|dry", None);
    Some(Picture::Reverb { decay, pre: seconds(pp).unwrap_or(0.0), damp: pct(damp, 0.5), mix: pct(mp, 0.3), knobs: some(&[if d.is_some() { dp } else { sp }, pp, damp, mp]) })
}

fn filter_type_of(text: &str) -> Option<FilterType> {
    let t = text.to_lowercase();
    let m = |s: &str| re(s).is_match(&t);
    if m(r"high\s*-?pass|\bhp|hpf|low\s*-?cut") { Some(FilterType::Hp) }
    else if m(r"band\s*-?pass|\bbp|bpf") { Some(FilterType::Bp) }
    else if m(r"notch|band\s*-?reject|\bbr\b") { Some(FilterType::Notch) }
    else if m(r"low\s*-?pass|\blp|lpf|high\s*-?cut") { Some(FilterType::Lp) }
    else { None }
}

fn filter(ps: &[Param], name: &str) -> Option<Picture> {
    let fp = find(ps, r"cutoff|cut-off|freq", None)?;
    let (f, fu) = parse(&fp.text, &fp.unit)?;
    if (fu != "hz" && !fu.is_empty()) || !(10.0..=30000.0).contains(&f) { return None; }
    let rp = find(ps, r"reso|\bq\b|emphasis|peak", None);
    // Resonance in dB, %, 0..1 or a Q; 0.71 is none.
    let q = match rp.and_then(|p| parse(&p.text, &p.unit)) {
        None => 0.71,
        Some((x, u)) if u == "db" => 0.71 * 10f64.powf(x / 20.0),
        Some((x, u)) if u == "%" => 0.71 + (x / 100.0) * 8.0,
        Some((x, _)) if x <= 1.0 && find(ps, r"\bq\b", None).is_none() => 0.71 + x * 8.0,
        Some((x, _)) => x,
    };
    let tp = find(ps, r"type|mode|shape|response", None);
    let ty = tp.and_then(|t| filter_type_of(&t.text)).or_else(|| filter_type_of(name)).unwrap_or(FilterType::Lp);
    let sp = find(ps, r"slope|pole|order", None);
    let st = format!("{} {}", sp.map_or("", |s| s.text.as_str()), tp.map_or("", |t| t.text.as_str()));
    let slope = match re(r"(?i)(6|12|18|24|36|48)\s*(db)?|([1-8])\s*-?\s*pole").captures(&st) {
        None => 12.0,
        Some(c) => match c.get(3) { Some(p) => 6.0 * p.as_str().parse::<f64>().unwrap_or(2.0), None => c[1].parse().unwrap_or(12.0) },
    };
    Some(Picture::Filter { f, q: q.clamp(0.3, 20.0), ty, slope, knobs: some(&[Some(fp), rp, tp.or(sp), find(ps, r"drive|mix|wet|env|amount", None)]) })
}

/// A filter's level in dB at f: 2-pole sections, the first with the resonance.
pub fn filter_at(f0: f64, q: f64, ty: FilterType, slope: f64, f: f64) -> f64 {
    let x = f / f0;
    let n = (slope / 12.0).max(1.0);
    let lp = |x: f64, q: f64| -10.0 * ((1.0 - x * x).powi(2) + (x / q).powi(2)).log10();
    let bp = |x: f64| -10.0 * (1.0 + (q * (x - 1.0 / x)).powi(2)).log10();
    let mut d = match ty {
        FilterType::Lp => lp(x, q) + (n - 1.0) * lp(x, 0.71),
        FilterType::Hp => lp(1.0 / x, q) + (n - 1.0) * lp(1.0 / x, 0.71),
        FilterType::Bp => bp(x) * n,
        FilterType::Notch => -10.0 * (1.0 + 1.0 / (q * (x - 1.0 / x)).powi(2).max(1e-6)).log10(),
    };
    if slope == 6.0 && matches!(ty, FilterType::Lp | FilterType::Hp) {
        d = -10.0 * (1.0 + (if ty == FilterType::Lp { x } else { 1.0 / x }).powi(2)).log10();
    }
    d.max(-60.0)
}

fn sat(ps: &[Param], name: &str) -> Option<Picture> {
    let dp = find(ps, r"drive|saturat|distort|\bgain\b|amount|input|\bdrv\b", Some(r"output|out gain|mix"))?;
    let drive = match parse(&dp.text, &dp.unit) { Some((x, u)) if u == "db" => x, Some((x, u)) if u == "%" => x / 100.0 * 24.0, _ => dp.v * 24.0 };
    let tp = find(ps, r"type|mode|shape|character|style|curve", None);
    let hard = re(r"hard|clip|fuzz|square").is_match(&format!("{} {name}", tp.map_or("", |t| t.text.as_str())).to_lowercase());
    // the curve is a soft or hard clip at that drive, not this plug-in's own
    Some(Picture::Sat { drive: drive.clamp(0.0, 48.0), hard, knobs: some(&[Some(dp), tp, find(ps, r"output|out gain|level", Some("input")), find(ps, r"mix|wet|dry", None)]) })
}

fn lfo(ps: &[Param], trem: bool, name: &str, bpm: f64) -> Option<Picture> {
    let rp = find(ps, r"rate|speed|freq|lfo", Some(r"mix|cutoff|sample"))?;
    let beats = note_beats(&rp.text);
    let hz = if beats.is_none() { parse(&rp.text, &rp.unit).filter(|(x, u)| u == "hz" && *x > 0.0).map(|r| r.0) } else { None };
    let dp = find(ps, r"depth|amount|intensity|width", None);
    let what = if !trem { Lfo::Mod } else if name.to_lowercase().contains("pan") { Lfo::Pan } else { Lfo::Trem };
    // a rate without Hz or a note: drawn at a guessed speed, marked approx.
    Some(Picture::Lfo { what, hz, beats, rate: rp.text.clone(), depth: pct(dp, 0.5), approx: hz.is_none() && beats.is_none(),
        knobs: some(&[Some(rp), dp, find(ps, r"feedback|shape|wave|voices|stages", None), find(ps, r"mix|wet|dry", None)]), bpm })
}

fn crush(ps: &[Param]) -> Option<Picture> {
    let bp = find(ps, r"\bbits?\b|bit.?depth|resolution|crush", None);
    let sp = find(ps, r"down.?sampl|sample.?rate|\brate\b|\bsr\b|decimat|redux|freq", None);
    let bits = bp.and_then(|p| parse(&p.text, &p.unit)).filter(|(x, u)| u != "%" && (1.0..=32.0).contains(x)).map(|b| b.0);
    // in Hz, or a factor of the sample rate ("x4", "4")
    let hz = sp.and_then(|p| parse(&p.text, &p.unit)).and_then(|(x, u)| if u == "hz" { Some(x) } else if (u.is_empty() || u == "x") && (1.0..=256.0).contains(&x) { Some(48000.0 / x) } else { None });
    if bits.is_none() && hz.is_none() { return None; }
    Some(Picture::Crush { bits, hz, knobs: some(&[bp, sp, find(ps, r"drive|gain", None), find(ps, r"mix|wet|dry", None)]) })
}

fn width(ps: &[Param]) -> Option<Picture> {
    let wp = find(ps, r"width|stereo|spread|separation|image", Some(r"band|freq|\bq\b|cross"))?;
    let r = parse(&wp.text, &wp.unit).filter(|r| r.1 == "%");
    Some(Picture::Width { width: r.as_ref().map_or(wp.v * 2.0, |r| r.0 / 100.0).clamp(0.0, 4.0), approx: r.is_none(),
        knobs: some(&[Some(wp), find(ps, r"mono|bass|low", Some("width")), find(ps, r"gain|output|level", None), find(ps, r"pan|balance", None)]) })
}

/// A de-noiser: what it takes out is measured from the sound, so any one gets the picture.
fn denoise(ps: &[Param]) -> Picture {
    let ap = find(ps, r"reduc|amount|strength|suppress|attenuat|de-?nois|noise.?(level|gain)", Some(r"thresh|sensitiv"));
    let knobs = some(&[ap, find(ps, r"thresh|sensitiv", None), find(ps, r"ambien|room|reverb|keep|mix|wet|dry|blend", Some("reduc")),
        find(ps, r"output|out gain|\bgain\b|level", Some(r"reduc|noise|thresh"))]);
    Picture::Denoise {
        amount: ap.map(|a| format!("{} {}{}", short_name(&a.name), a.text, if !a.unit.is_empty() && !a.text.contains(&a.unit) { format!(" {}", a.unit) } else { String::new() })),
        knobs: if knobs.is_empty() { ps.iter().take(4).cloned().collect() } else { knobs },
    }
}

fn deess(ps: &[Param], name: &str) -> Picture {
    let fp = find(ps, r"freq|split|cross|tune|focus|centre|center", None);
    let plosive = name.to_lowercase().contains("plos");
    let hz = fp.and_then(|p| parse(&p.text, &p.unit)).filter(|(x, u)| (u == "hz" || u.is_empty()) && (20.0..=20000.0).contains(x)).map(|r| r.0);
    let at = hz.unwrap_or(if plosive { 150.0 } else { 6000.0 });
    let tp = find(ps, r"thresh|sensitiv|amount|intensity", None);
    // it works from its frequency up (down, for plosives)
    Picture::Deess { f: at, lo: if plosive { 20.0 } else { at / 1.4 }, hi: if plosive { at * 1.4 } else { 20000.0 }, th: db(tp), plosive, approx: hz.is_none(),
        knobs: some(&[tp, fp, find(ps, r"range|reduction|depth|max", None), find(ps, r"mode|type|listen|output", Some("freq"))]) }
}

/// The picture for these parameters, or None to show knobs only. `bpm` times a synced LFO.
pub fn picture(kind: Option<Kind>, ps: &[Param], name: &str, bpm: f64) -> Option<Picture> {
    let named = |r: &str| { let r = re(r); ps.iter().any(|p| has(p, &r)) };
    // Without a kind, the parameters can still say it: a threshold is a compressor's.
    let k = kind.or_else(|| if named("thresh") && named(r"ratio|attack") { Some(Kind::Dyn) } else if named("feedback") && named(r"time|delay") { Some(Kind::Delay) }
        else if named(r"pre.?delay|decay") { Some(Kind::Reverb) } else { None })?;
    match k {
        Kind::Eq => eq(ps, name), Kind::Dyn => dyn_(ps, name), Kind::Delay => delay(ps), Kind::Reverb => reverb(ps),
        Kind::Filter => filter(ps, name), Kind::Sat => sat(ps, name), Kind::Mod => lfo(ps, false, name, bpm), Kind::Trem => lfo(ps, true, name, bpm),
        Kind::Crush => crush(ps), Kind::Width => width(ps), Kind::Denoise => Some(denoise(ps)), Kind::Deess => Some(deess(ps, name)),
    }
}

/// What a card shows (TrackView.tsx Card): the kind Configure saved ("none": no picture), else the plug-in's own kind
/// (tags, then name); an EQ that the parameters don't describe gets a curve measured while it runs.
pub fn for_card(saved: Option<&str>, tags: &str, name: &str, ps: &[Param], running: bool, bpm: f64) -> Option<Picture> {
    if saved == Some("none") { return None; }
    let kind = saved.and_then(Kind::from_word).or_else(|| kind_of(tags, name));
    let found = if ps.is_empty() { None } else { picture(kind, ps, name, bpm) };
    found.or_else(|| (kind == Some(Kind::Eq) && running).then(measured_eq))
}

static SHORT: LazyLock<Vec<(Regex, &'static str)>> = LazyLock::new(|| [
    (r"frequency|freq\b", "Freq"), (r"threshold", "Thresh"), (r"feedback", "Fdbk"), (r"pre.?delay", "Pre-dly"),
    (r"damping", "Damp"), (r"high.?cut", "Hi Cut"), (r"low.?cut", "Lo Cut"), (r"bandwidth", "Width"), (r"makeup", "Makeup"), (r"output|master", "Output"),
    (r"decay", "Decay"), (r"dry.?/?.?wet|\bmix\b", "Mix"), (r"resonance", "Res"), (r"cutoff", "Cutoff"),
    (r"sensitiv", "Sens"), (r"reduction", "Reduce"), (r"ambien", "Ambience"),
].into_iter().map(|(r, s)| (re(r), s)).collect());
static BAND_PREFIX: LazyLock<Regex> = LazyLock::new(|| re(r"(?i)^band\s*\d+\s*"));
static NUM_SUFFIX: LazyLock<Regex> = LazyLock::new(|| re(r"\s*\d+$"));

/// A knob's label on a picture device: Live-short, without the band ("Band 2 Frequency" is "Freq").
pub fn short_name(name: &str) -> String {
    let n = name.to_lowercase();
    if let Some((_, s)) = SHORT.iter().find(|(r, _)| r.is_match(&n)) { return s.to_string(); }
    let s = NUM_SUFFIX.replace(&BAND_PREFIX.replace(name, ""), "").to_string();
    if s.is_empty() { name.to_string() } else { s }
}

fn hz_text(f: f64) -> String { if f >= 1000.0 { format!("{:.1} kHz", f / 1000.0) } else { format!("{} Hz", f.round()) } }
fn minus(s: String) -> String { s.replacen('-', "−", 1) }
fn filter_name(t: FilterType) -> &'static str { match t { FilterType::Lp => "Low-pass", FilterType::Hp => "High-pass", FilterType::Bp => "Band-pass", FilterType::Notch => "Notch" } }

/// A short description for VoiceOver.
pub fn describe(pic: &Picture, sel: usize) -> String {
    match pic {
        Picture::Eq { measured: true, .. } => "EQ curve, measured from the sound going in and out".into(),
        Picture::Eq { bands, .. } => format!("EQ curve, {} band{}{}", bands.len(), if bands.len() == 1 { "" } else { "s" },
            bands.get(sel).map_or(String::new(), |b| format!("; {}: {:.1} dB at {} Hz", b.label, b.g, b.f.round()))),
        Picture::Dyn { gate: true, th, .. } => format!("Gate: threshold {th:.1} dB"),
        Picture::Dyn { th, ratio, .. } => format!("Compressor curve: threshold {th:.1} dB, ratio {ratio:.1} to 1"),
        Picture::Delay { fb, .. } => format!("Delay repeats, feedback {}%", (fb * 100.0).round()),
        Picture::Filter { ty, f, .. } => format!("{} filter at {} Hz", filter_name(*ty), f.round()),
        Picture::Sat { drive, .. } => format!("Saturation curve, drive {drive:.1} dB"),
        Picture::Lfo { what, hz, rate, depth, .. } => format!("{}: rate {}, depth {}%", match what { Lfo::Trem => "Tremolo", Lfo::Pan => "Auto-pan", Lfo::Mod => "Modulation" },
            hz.map_or(rate.clone(), |h| format!("{h:.2} Hz")), (depth * 100.0).round()),
        Picture::Crush { bits, hz, .. } => format!("Bitcrusher{}{}", bits.map_or(String::new(), |b| format!(", {b} bits")), hz.map_or(String::new(), |h| format!(", {} Hz", h.round()))),
        Picture::Width { width, .. } => format!("Stereo width {}%", (width * 100.0).round()),
        Picture::Denoise { .. } => "De-noiser: what it removes, measured from the sound going in and out".into(),
        Picture::Deess { plosive, f, th, .. } => format!("{} at {}{}", if *plosive { "De-plosive" } else { "De-esser" }, hz_text(*f), th.map_or(String::new(), |t| format!(", threshold {t:.1} dB"))),
        Picture::Reverb { decay, .. } => format!("Reverb tail, about {decay:.1} s"),
    }
}

// ---------- drawing ----------

/// The picture's colors, by role (FxPicture.tsx: curve accent, grid fill-2, text fg-3, dot fg, disp page, mark warning).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ink { Curve, Grid, Text, Dot, Disp, Mark }

/// One thing to paint, in px from the picture's top left.
#[derive(Clone, Debug, PartialEq)]
pub enum Mark {
    /// A polyline (`dash`: 2 on, 3 off), `alpha` over its ink.
    Line { pts: Vec<(f32, f32)>, w: f32, ink: Ink, alpha: f32, dash: bool },
    /// A filled polygon.
    Fill { pts: Vec<(f32, f32)>, ink: Ink, alpha: f32 },
    /// A filled circle, with an outline in `ring` when given.
    Dot { x: f32, y: f32, r: f32, ink: Ink, ring: Option<Ink> },
    /// Words: `y` is the baseline; `right` aligns their end at `x`.
    Text { x: f32, y: f32, s: String, size: f32, ink: Ink, right: bool },
}


/// Seconds between labeled grid lines, so labels sit at least 34 px apart.
/// Past the steps (a saved time far out of range) at most 16 lines, so the drawing's work stays bounded.
fn seconds_step(span: f64, width: f32) -> f64 {
    [1.0, 2.0, 5.0, 10.0, 15.0, 30.0, 60.0, 120.0].into_iter().find(|st| (st / span) as f32 * width >= 34.0).unwrap_or((span / 16.0).max(120.0))
}

fn rect(x: f32, y: f32, w: f32, h: f32) -> Vec<(f32, f32)> { vec![(x, y), (x + w, y), (x + w, y + h), (x, y + h)] }
fn arc(cx: f32, cy: f32, r: f32, a0: f32, a1: f32) -> Vec<(f32, f32)> {
    let n = (((a1 - a0).abs() / 0.08).ceil() as usize).max(2);
    (0..=n).map(|i| { let a = a0 + (a1 - a0) * i as f32 / n as f32; (cx + r * a.cos(), cy + r * a.sin()) }).collect()
}

/// The picture in a `w` x `h` box: the shapes and words to paint, back to front. `sel` is an EQ's picked band.
pub fn draw(pic: &Picture, sel: usize, w: f32, h: f32) -> Vec<Mark> {
    let mut m: Vec<Mark> = vec![];
    let line = |m: &mut Vec<Mark>, pts: Vec<(f32, f32)>, wd: f32, ink: Ink| m.push(Mark::Line { pts, w: wd, ink, alpha: 1.0, dash: false });
    let vline = |m: &mut Vec<Mark>, x: f32| { let x = x.round() + 0.5; m.push(Mark::Line { pts: vec![(x, 0.0), (x, h)], w: 1.0, ink: Ink::Grid, alpha: 1.0, dash: false }) };
    // A grid line's frequency right of it, or left of it where it would run past the box's edge (the truncation
    // rules: "10k" read "10" on a narrow card). 6 pt a letter at 10 pt is a little over Inter's digits.
    let label = |m: &mut Vec<Mark>, s: &str, x: f32| {
        let right = x + 3.0 + s.chars().count() as f32 * 6.0 > w;
        m.push(Mark::Text { x: if right { x - 3.0 } else { x + 3.0 }, y: h - 3.0, s: s.into(), size: 10.0, ink: Ink::Text, right })
    };
    // Readouts sit in the top-left corner, always (Leo 2026-12-04, pin "value position should be fixed").
    let corner = |m: &mut Vec<Mark>, s: String| m.push(Mark::Text { x: 4.0, y: 11.0, s, size: 10.0, ink: Ink::Dot, right: false });
    let words = |m: &mut Vec<Mark>, s: String, x: f32, y: f32, size: f32, ink: Ink| m.push(Mark::Text { x, y, s, size, ink, right: false });
    let dot = |m: &mut Vec<Mark>, x: f32, y: f32| m.push(Mark::Dot { x, y, r: 3.5, ink: Ink::Dot, ring: None });
    let log_x = |f: f64, width: f32| ((f / 20.0).ln() / 1000f64.ln()) as f32 * width;
    match pic {
        Picture::Eq { bands, measured, .. } => {
            let y = |d: f64| h / 2.0 - (d as f32 / 18.0) * (h / 2.0 - 4.0);
            for f in [100.0, 1000.0, 10000.0] { vline(&mut m, log_x(f, w)); }
            line(&mut m, vec![(0.0, (h / 2.0).round() + 0.5), (w, (h / 2.0).round() + 0.5)], 1.0, Ink::Grid);
            if *measured {
                words(&mut m, "play to measure".into(), 4.0, 11.0, 10.0, Ink::Text);
            } else {
                let pts: Vec<(f32, f32)> = (0..=((w / 1.5) as usize)).map(|i| { let x = i as f32 * 1.5; (x, y(eq_at(bands, 20.0 * 1000f64.powf((x / w) as f64)))) }).collect();
                let mut fill = pts.clone(); fill.push((w, h / 2.0)); fill.push((0.0, h / 2.0));
                m.push(Mark::Fill { pts: fill, ink: Ink::Curve, alpha: 0.15 });
                line(&mut m, pts, 1.5, Ink::Curve);
                for (i, b) in bands.iter().enumerate() {
                    let cy = if matches!(b.shape, Shape::LCut | Shape::HCut | Shape::Notch) { h / 2.0 } else { y(eq_at(bands, b.f)) };
                    m.push(Mark::Dot { x: log_x(b.f, w), y: cy, r: if i == sel { 4.5 } else { 3.5 }, ink: if i == sel { Ink::Dot } else { Ink::Disp }, ring: Some(if b.on { Ink::Dot } else { Ink::Text }) });
                }
            }
            label(&mut m, "1k", log_x(1000.0, w)); label(&mut m, "10k", log_x(10000.0, w));
        }
        Picture::Dyn { th, ratio, gate, .. } => {
            let (s, ox, oy) = (h - 6.0, 3.0, 3.0);
            let x = |d: f64| ox + ((d + 60.0) / 60.0) as f32 * s;
            let y = |d: f64| oy + s - ((d + 60.0) / 60.0) as f32 * s;
            let out = |i: f64| if *gate { if i < *th { -60.0 + (i + 60.0) * 0.15 } else { i } } else if i < *th { i } else { th + (i - th) / ratio };
            let mut sq = rect(ox + 0.5, oy + 0.5, s, s); sq.push(sq[0]);
            line(&mut m, sq, 1.0, Ink::Grid);
            m.push(Mark::Line { pts: vec![(x(-60.0), y(-60.0)), (x(0.0), y(0.0))], w: 1.0, ink: Ink::Grid, alpha: 1.0, dash: true });
            if *gate { let gx = x(th.max(-60.0)).round() + 0.5; m.push(Mark::Line { pts: vec![(gx, oy), (gx, oy + s)], w: 1.0, ink: Ink::Text, alpha: 0.5, dash: false }); }
            line(&mut m, (-60..=0).map(|i| (x(i as f64), y(out(i as f64)))).collect(), 1.5, Ink::Curve);
            let t = th.max(-60.0);
            m.push(Mark::Dot { x: x(t), y: y(out(t)), r: 3.0, ink: Ink::Mark, ring: None });
            let tx = ox + s + 10.0;
            words(&mut m, if *gate { "Gate".into() } else if *ratio >= 20.0 { "∞:1".into() } else { format!("{ratio:.1}:1") }, tx, oy + 14.0, 11.0, Ink::Text);
            words(&mut m, minus(format!("{th:.1} dB")), tx, oy + 30.0, 11.0, Ink::Text);
        }
        Picture::Delay { seconds, beats, fb, mix, .. } => {
            // Taps on a beat grid for a synced time, else on seconds; heights in dB.
            let step = beats.or(*seconds).unwrap_or(0.5);
            let span = if beats.is_some() { 4.0 } else { (step * 4.0).ceil().max(1.0) };
            let x = |t: f64| 3.0 + (t / span) as f32 * (w - 6.0);
            let (base, top) = (h - 13.0, 4.0);
            let every = if beats.is_some() { 1.0 } else { seconds_step(span, w - 6.0) };
            let mut t = every; while t < span { vline(&mut m, x(t)); t += every; }
            m.push(Mark::Fill { pts: rect(x(0.0) - 1.0, top, 2.0, base - top), ink: Ink::Dot, alpha: 1.0 });
            let (mut a, mut t) = (*mix, step);
            while t <= span + 1e-6 && a > 0.004 && step > 0.01 {
                let bh = (base - top) * (1.0 + (20.0 * a.log10()) as f32 / 48.0).max(0.0);
                m.push(Mark::Fill { pts: rect(x(t) - 1.5, base - bh, 3.0, bh), ink: Ink::Curve, alpha: 1.0 });
                a *= fb * 0.95;
                t += step;
            }
            let mut t = every;
            while t < span { label(&mut m, &if beats.is_some() { if t == 1.0 { "beat 2".into() } else { format!("{}", t + 1.0) } } else { format!("{t} s") }, x(t)); t += every; }
        }
        Picture::Reverb { decay, pre, damp, mix, .. } => {
            let span = (pre + decay * 1.1).ceil().max(2.0);
            let x = |t: f64| 3.0 + (t / span) as f32 * (w - 6.0);
            let (base, top) = (h - 13.0, 4.0);
            let every = seconds_step(span, w - 6.0);
            let mut t = every; while t < span { vline(&mut m, x(t)); t += every; }
            m.push(Mark::Fill { pts: rect(x(0.0) - 1.0, top, 2.0, base - top), ink: Ink::Dot, alpha: 1.0 });
            let mut tail = vec![(x(*pre), base)];
            let mut px = x(*pre);
            while px <= w - 3.0 {
                let t = ((px - 3.0) / (w - 6.0)) as f64 * span - pre;
                tail.push((px, base - (base - top) * ((1.0 - t / decay).max(0.0) * (0.4 + 0.6 * mix)) as f32));
                px += 2.0;
            }
            tail.push((w - 3.0, base));
            m.push(Mark::Fill { pts: tail.clone(), ink: Ink::Curve, alpha: 0.15 + 0.25 * (1.0 - *damp as f32) });
            let mut closed = tail; closed.push(closed[0]);
            line(&mut m, closed, 1.5, Ink::Curve);
            let mut t = every; while t < span { label(&mut m, &format!("{t} s"), x(t)); t += every; }
        }
        Picture::Filter { f, q, ty, slope, .. } => {
            let y = |d: f64| (h * 0.35 - (d as f32 / 36.0) * h * 0.65).max(2.0);
            for fr in [100.0, 1000.0, 10000.0] { vline(&mut m, log_x(fr, w)); }
            let at = |fr: f64| filter_at(*f, *q, *ty, *slope, fr);
            let pts: Vec<(f32, f32)> = (0..=((w / 1.5) as usize)).map(|i| { let x = i as f32 * 1.5; (x, y(at(20.0 * 1000f64.powf((x / w) as f64))).min(h + 2.0)) }).collect();
            let mut fill = pts.clone(); fill.push((w, h)); fill.push((0.0, h));
            m.push(Mark::Fill { pts: fill, ink: Ink::Curve, alpha: 0.15 });
            line(&mut m, pts, 1.5, Ink::Curve);
            dot(&mut m, log_x(*f, w), y(at(*f)).min(h - 4.0));
            label(&mut m, "1k", log_x(1000.0, w)); label(&mut m, "10k", log_x(10000.0, w));
            corner(&mut m, format!("{}{}", filter_name(*ty), if matches!(ty, FilterType::Lp | FilterType::Hp) { format!(" {slope}") } else { String::new() }));
        }
        Picture::Sat { drive, hard, .. } => {
            let (s, ox, oy, k) = (h - 6.0, 3.0, 3.0, 10f64.powf(drive / 20.0));
            let x = |v: f64| ox + ((v + 1.0) / 2.0) as f32 * s;
            let y = |v: f64| oy + s - ((v + 1.0) / 2.0) as f32 * s;
            let bend = |v: f64| if *hard { (v * k).clamp(-1.0, 1.0) } else { (v * k).tanh() / k.max(1.0).tanh() };
            let mut sq = rect(ox + 0.5, oy + 0.5, s, s); sq.push(sq[0]);
            line(&mut m, sq, 1.0, Ink::Grid);
            m.push(Mark::Line { pts: vec![(x(-1.0), y(-1.0)), (x(1.0), y(1.0))], w: 1.0, ink: Ink::Grid, alpha: 1.0, dash: true });
            let knee = (1.0 / k).min(1.0); // past here it bends
            if knee < 0.98 {
                m.push(Mark::Fill { pts: rect(x(-1.0), oy, x(-knee) - x(-1.0), s), ink: Ink::Mark, alpha: 0.12 });
                m.push(Mark::Fill { pts: rect(x(knee), oy, x(1.0) - x(knee), s), ink: Ink::Mark, alpha: 0.12 });
            }
            line(&mut m, (0..=80).map(|i| { let v = -1.0 + i as f64 / 40.0; (x(v), y(bend(v))) }).collect(), 1.5, Ink::Curve);
            let tx = ox + s + 10.0;
            words(&mut m, if *hard { "Hard clip".into() } else { "Soft clip".into() }, tx, oy + 14.0, 11.0, Ink::Text);
            words(&mut m, format!("Drive {drive:.1} dB"), tx, oy + 30.0, 11.0, Ink::Text);
        }
        Picture::Lfo { what, hz, beats, rate, depth, bpm, .. } => {
            let per = hz.map(|h| 1.0 / h).or(beats.map(|b| b * 60.0 / bpm.max(1.0))).unwrap_or(1.0);
            let span = (per * 2.0).clamp(1.0, 8.0);
            let x = |t: f64| (t / span) as f32 * w;
            let every = seconds_step(span, w);
            let mut t = every; while t < span { vline(&mut m, x(t)); t += every; }
            let wave = |t: f64| (t / per * std::f64::consts::TAU).sin() as f32;
            let pan = *what == Lfo::Pan;
            let (top, bot, d) = (16.0, h - 6.0, *depth as f32);
            let y = |t: f64| if *what == Lfo::Trem { top + (bot - top) * d * (0.5 - 0.5 * wave(t)) } else { (top + bot) / 2.0 - wave(t) * ((bot - top) / 2.0) * if pan { d } else { d.max(0.15) } };
            if !pan && *what != Lfo::Trem { let my = ((top + bot) / 2.0).round() + 0.5; line(&mut m, vec![(0.0, my), (w, my)], 1.0, Ink::Grid); }
            let x0 = if pan { 12.0 } else { 0.0 };
            let n = ((w - x0) / 1.5) as usize;
            line(&mut m, (0..=n).map(|i| { let px = x0 + i as f32 * 1.5; (px, y((px / w) as f64 * span)) }).collect(), 1.5, Ink::Curve);
            if pan { words(&mut m, "L".into(), 2.0, top + 4.0, 10.0, Ink::Text); words(&mut m, "R".into(), 2.0, bot + 2.0, 10.0, Ink::Text); }
            let rate = match hz { Some(h) if *h < 10.0 => format!("{h:.2} Hz"), Some(h) => format!("{h:.1} Hz"), None => rate.clone() };
            corner(&mut m, format!("{rate} · Depth {}%", (depth * 100.0).round()));
        }
        Picture::Crush { bits, hz, .. } => {
            // A 1 kHz sine over 2 ms, and what's left of it: steps for the bits, holds for the rate.
            let (mid, amp) = (h / 2.0 + 4.0, h / 2.0 - 12.0);
            line(&mut m, vec![(0.0, mid.round() + 0.5), (w, mid.round() + 0.5)], 1.0, Ink::Grid);
            let sine = |x: f32| (x / w * std::f32::consts::PI * 4.0).sin();
            line(&mut m, (0..=(w as usize)).map(|x| (x as f32, mid - sine(x as f32) * amp)).collect(), 1.0, Ink::Text);
            let step = bits.map_or(0.0, |b| 2.0 / (2f32.powf(b.min(8.0) as f32) - 1.0));
            let hold = hz.map_or(1.0, |hz| ((w / 0.002) / hz as f32).max(1.0));
            let q = |v: f32| if step > 0.0 { -1.0 + ((v + 1.0) / step).round() * step } else { v };
            let mut pts = vec![];
            let mut x = 0.0;
            while x <= w { let yv = mid - q(sine(x)) * amp; pts.push((x, yv)); pts.push(((x + hold).min(w), yv)); x += hold; }
            line(&mut m, pts, 1.5, Ink::Curve);
            let b = bits.map_or(String::new(), |b| format!("{} bit{}", if b.fract() == 0.0 { format!("{b}") } else { format!("{b:.1}") }, if b == 1.0 { "" } else { "s" }));
            let r = hz.map_or(String::new(), |h| if h >= 1000.0 { format!("{:.1} kHz", h / 1000.0) } else { format!("{} Hz", h.round()) });
            corner(&mut m, [b, r].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · "));
        }
        Picture::Denoise { amount, .. } => {
            for f in [100.0, 1000.0, 10000.0] { vline(&mut m, log_x(f, w)); }
            if let Some(a) = amount { words(&mut m, a.clone(), 4.0, 11.0, 10.0, Ink::Text); }
            corner(&mut m, "Play to see what it removes".into());
            label(&mut m, "1k", log_x(1000.0, w)); label(&mut m, "10k", log_x(10000.0, w));
        }
        Picture::Deess { f, lo, hi, th, plosive, .. } => {
            let pw = w - 6.0 - 6.0;
            let x = |fr: f64| log_x(fr, pw);
            for fr in [100.0, 1000.0, 10000.0] { vline(&mut m, x(fr)); }
            m.push(Mark::Fill { pts: rect(x(*lo), 0.0, x(*hi) - x(*lo), h), ink: Ink::Mark, alpha: 0.14 });
            let fx = x(*f).round() + 0.5;
            line(&mut m, vec![(fx, 14.0), (fx, h)], 1.5, Ink::Curve);
            dot(&mut m, fx, 14.0);
            let tx = if *f > 2000.0 { 4.0 } else { fx + 8.0 };
            words(&mut m, format!("{} {}", if *plosive { "De-plosive" } else { "De-ess" }, hz_text(*f)), tx, 11.0, 10.0, Ink::Text);
            if let Some(t) = th { words(&mut m, minus(format!("Thresh {t:.1} dB")), tx, 23.0, 10.0, Ink::Text); }
            label(&mut m, "1k", x(1000.0));
        }
        Picture::Width { width, .. } => {
            // The width as an arc; the needle (the output's correlation) needs the app's levels.
            let r = h - 14.0;
            let (cx, cy) = ((w / 2.0 - 30.0).min(r + 6.0), h - 6.0);
            line(&mut m, arc(cx, cy, r, std::f32::consts::PI, std::f32::consts::TAU), 1.0, Ink::Grid);
            let spread = (std::f32::consts::FRAC_PI_4 * *width as f32).min(std::f32::consts::FRAC_PI_2);
            let a = arc(cx, cy, r, -std::f32::consts::FRAC_PI_2 - spread, -std::f32::consts::FRAC_PI_2 + spread);
            let mut wedge = vec![(cx, cy)]; wedge.extend(a.iter().copied());
            m.push(Mark::Fill { pts: wedge, ink: Ink::Curve, alpha: 0.18 });
            line(&mut m, a, 1.5, Ink::Curve);
            let ly = if cy + 4.0 > h { h - 1.0 } else { cy + 4.0 };
            words(&mut m, "mono".into(), cx - r, ly, 10.0, Ink::Text);
            m.push(Mark::Text { x: cx + r, y: ly, s: "wide".into(), size: 10.0, ink: Ink::Text, right: true });
            let tx = cx + r + 12.0;
            words(&mut m, format!("Width {}%", (width * 100.0).round()), tx, 16.0, 11.0, Ink::Text);
            words(&mut m, "Correlation".into(), tx, 34.0, 11.0, Ink::Text);
            words(&mut m, "—".into(), tx, 48.0, 11.0, Ink::Dot);
        }
    }
    m
}

/// The band an EQ click picks: the nearest to `x` (0..1 across the picture).
pub fn band_at(bands: &[Band], x: f32) -> usize {
    let bx = |b: &Band| ((b.f / 20.0).ln() / 1000f64.ln()) as f32;
    bands.iter().enumerate().fold(0, |best, (i, b)| if (bx(b) - x).abs() < (bx(&bands[best]) - x).abs() { i } else { best })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn p(name: &str, text: &str) -> Param { Param { i: 0, id: name.into(), name: name.into(), unit: String::new(), v: 0.5, text: text.into(), steps: 0, def: None } }

    #[test]
    fn numbers_and_units() {
        assert_eq!(parse("1.2 kHz", ""), Some((1200.0, "hz".into())));
        assert_eq!(parse("−6.0 dB", ""), Some((-6.0, "db".into())));
        assert_eq!(parse("250 ms", ""), Some((0.25, "s".into())));
        assert_eq!(parse("4.0:1", ""), Some((4.0, ":".into())));
        assert_eq!(parse("off", ""), None);
    }
    #[test]
    fn kinds_from_tags_then_name() {
        assert_eq!(kind_of("Fx|EQ", "Pro-Q"), Some(Kind::Eq));
        assert_eq!(kind_of("Dynamics", "Pro-DS"), Some(Kind::Deess));
        assert_eq!(kind_of("", "AUDelay"), Some(Kind::Delay));
        assert_eq!(kind_of("", "Test Gain"), None);
    }
    #[test]
    fn a_compressor_has_a_curve() {
        let d = picture(None, &[p("Threshold", "-18.0 dB"), p("Ratio", "4.0:1"), p("Attack", "10 ms")], "Comp", 120.0).unwrap();
        assert!(matches!(d, Picture::Dyn { th, ratio, gate: false, .. } if th == -18.0 && ratio == 4.0));
        assert!(picture(None, &[p("Gain", "1.0x")], "Gain", 120.0).is_none());
        assert!(for_card(Some("none"), "", "Comp", &[p("Threshold", "-18 dB"), p("Ratio", "4:1")], true, 120.0).is_none());
    }
    #[test]
    fn an_eq_has_bands_and_a_curve() {
        let ps = [p("Band 1 Frequency", "100 Hz"), p("Band 1 Gain", "3.0 dB"), p("Band 2 Frequency", "2.5 kHz"), p("Band 2 Gain", "-6 dB"), p("Band 2 Q", "1.0")];
        let Some(Picture::Eq { bands, .. }) = picture(Some(Kind::Eq), &ps, "EQ", 120.0) else { panic!() };
        assert_eq!(bands.len(), 2);
        assert_eq!((bands[1].f, bands[1].g, bands[1].label.as_str()), (2500.0, -6.0, "Band 2"));
        assert_eq!(loudest(&bands), 1);
        assert!((eq_at(&bands, 2500.0) - -6.0).abs() < 0.1);
        assert_eq!(short_name("Band 2 Frequency"), "Freq");
        assert_eq!(for_card(None, "EQ", "My EQ", &[p("Drive", "3")], true, 120.0), Some(measured_eq()));
    }
    #[test]
    fn delays_reverbs_and_filters() {
        let d = picture(None, &[p("Delay Time", "1/8"), p("Feedback", "40 %")], "", 120.0).unwrap();
        assert!(matches!(d, Picture::Delay { beats: Some(b), fb, .. } if b == 0.5 && (fb - 0.4).abs() < 1e-9));
        let r = picture(Some(Kind::Reverb), &[p("Decay", "2.5 s"), p("Pre-delay", "20 ms")], "", 120.0).unwrap();
        assert!(matches!(r, Picture::Reverb { decay, pre, .. } if decay == 2.5 && (pre - 0.02).abs() < 1e-9));
        let f = picture(Some(Kind::Filter), &[p("Cutoff", "1 kHz"), p("Type", "High-pass")], "", 120.0).unwrap();
        let Picture::Filter { ty, f: fc, q, slope, .. } = f else { panic!() };
        assert_eq!((ty, fc), (FilterType::Hp, 1000.0));
        assert!(filter_at(fc, q, ty, slope, 100.0) < -30.0 && filter_at(fc, q, ty, slope, 10000.0).abs() < 1.0);
    }
    #[test]
    fn every_kind_draws_inside_its_box() {
        let ps = [p("Rate", "0.5 Hz"), p("Depth", "70 %"), p("Bits", "3"), p("Width", "140 %"), p("Drive", "9 dB"), p("Frequency", "6.5 kHz"), p("Threshold", "-30 dB")];
        for (k, _, _) in KINDS {
            let Some(pic) = picture(Some(k), &ps, "Thing", 120.0) else { continue };
            let marks = draw(&pic, 0, 180.0, 64.0);
            assert!(!marks.is_empty(), "{k:?} draws");
            for mk in marks { if let Mark::Text { s, .. } = mk { assert!(!s.contains("NaN"), "{k:?}: {s}"); } }
        }
    }

    #[test]
    fn far_out_times_draw_little() {
        let delay = Picture::Delay { seconds: Some(1e9), beats: None, fb: 2.0, mix: 1.0, knobs: vec![] };
        let verb = Picture::Reverb { decay: 1e12, pre: 1e9, damp: 0.5, mix: 1.0, knobs: vec![] };
        for p in [delay, verb] { assert!(draw(&p, 0, 300.0, 80.0).len() < 400, "{p:?}"); }
    }

    // Parameter lists shaped like real plug-ins' (was web/scripts/plugin-picture-test.mjs).
    fn pv(name: &str, text: &str, v: f64, steps: i64) -> Param { Param { v, steps, ..p(name, text) } }
    fn near(a: f64, b: f64, e: f64) -> bool { (a - b).abs() <= e * b.abs().max(1.0) }
    fn names(ps: &[Param]) -> Vec<&str> { ps.iter().map(|p| p.name.as_str()).collect() }

    #[test]
    fn a_parameters_own_unit_counts_when_the_text_has_none() { assert_eq!(parse("440", "Hz"), Some((440.0, "hz".into()))); }

    #[test]
    fn kinds_from_vst3_au_and_clap_tags() {
        assert_eq!(kind_of("Equalizer", "AUNBandEQ"), Some(Kind::Eq));
        assert_eq!(kind_of("audio-effect|reverb|stereo", "X"), Some(Kind::Reverb));
        assert_eq!(kind_of("", "Bus Comp"), Some(Kind::Dyn));
        assert_eq!(kind_of("Fx", "Grit Box"), None);
        assert_eq!(kind_of("audio-effect|stereo", "Grit Box"), None, "CLAP's stereo feature isn't a width plug-in");
    }

    #[test]
    fn dialogue_tools_go_by_name_before_dynamics_tags() {
        assert_eq!(kind_of("Fx", "DePlosive: Dialogue"), Some(Kind::Deess));
        assert_eq!(kind_of("Fx|Dynamics", "RX 11 Voice De-noise"), Some(Kind::Denoise));
        assert_eq!(kind_of("Fx|Restoration", "Something"), Some(Kind::Denoise));
        assert_eq!(kind_of("", "DNS One"), Some(Kind::Denoise));
        assert_eq!(kind_of("", "Noise Gate"), Some(Kind::Dyn));
    }

    #[test]
    fn a_pro_q_like_eq_reads_its_numbered_bands() {
        let ps = [pv("Band 1 Used", "Used", 1.0, 2), p("Band 1 Frequency", "80.0 Hz"), p("Band 1 Gain", "0.0 dB"), p("Band 1 Q", "0.71"),
            p("Band 1 Shape", "Low Cut"), pv("Band 2 Used", "Used", 1.0, 2), p("Band 2 Frequency", "1.20 kHz"), p("Band 2 Gain", "+4.0 dB"),
            p("Band 2 Q", "1.00"), p("Band 2 Shape", "Bell"), pv("Band 3 Used", "Not Used", 0.0, 2), p("Band 3 Frequency", "8.00 kHz"),
            p("Band 3 Gain", "0.0 dB"), p("Band 3 Shape", "High Shelf"), p("Output Level", "0.0 dB")];
        let Some(Picture::Eq { bands, out, .. }) = picture(Some(Kind::Eq), &ps, "Pro-Q 3", 120.0) else { panic!("an EQ picture") };
        assert_eq!(bands.iter().map(|b| b.shape).collect::<Vec<_>>(), [Shape::LCut, Shape::Bell, Shape::HShelf]);
        assert_eq!(bands.iter().map(|b| b.on).collect::<Vec<_>>(), [true, true, false]);
        assert!(near(eq_at(&bands, 1200.0), 4.0, 0.05), "{}", eq_at(&bands, 1200.0));
        assert_eq!(out.map(|p| p.name), Some("Output Level".into()));
        assert_eq!(names(&bands[1].knobs), ["Band 2 Frequency", "Band 2 Gain", "Band 2 Q", "Band 2 Shape"]);
    }

    #[test]
    fn apples_n_band_eq_has_bandwidth_in_octaves() {
        let ps = [p("Frequency 1", "100 Hz"), p("Gain 1", "-6 dB"), p("Bandwidth 1", "1 oct"), p("Filter Type 1", "Parametric"),
            p("Frequency 2", "5000 Hz"), p("Gain 2", "3 dB"), p("Bandwidth 2", "2 oct"), p("Filter Type 2", "2nd Order Butterworth Low Pass")];
        let Some(Picture::Eq { bands, .. }) = picture(kind_of("Equalizer", "AUNBandEQ"), &ps, "AUNBandEQ", 120.0) else { panic!("an EQ picture") };
        assert_eq!(bands.iter().map(|b| b.shape).collect::<Vec<_>>(), [Shape::Bell, Shape::HCut]);
        assert!(near(bands[0].q, 1.41, 0.02), "{}", bands[0].q);
    }

    #[test]
    fn filters_take_their_type_from_the_name_or_mode() {
        let lp = picture(kind_of("Filter", "AULowpass"), &[p("Cutoff Frequency", "6900 Hz"), p("Resonance", "0 dB")], "AULowpass", 120.0);
        let Some(Picture::Filter { f, q, ty, slope, .. }) = lp else { panic!("a filter picture") };
        assert_eq!((ty, f), (FilterType::Lp, 6900.0));
        assert!(near(q, 0.71, 0.01));
        assert!(near(filter_at(f, q, ty, slope, 6900.0), -3.0, 0.05) && near(filter_at(f, q, ty, slope, 27600.0), -24.0, 0.05));
        let hp = picture(kind_of("Fx|Filter", "Some Filter"), &[p("Cutoff", "200 Hz"), p("Resonance", "50 %"), p("Mode", "HP 24")], "Some Filter", 120.0);
        let Some(Picture::Filter { f, q, ty, slope, .. }) = hp else { panic!("a filter picture") };
        assert_eq!((ty, slope), (FilterType::Hp, 24.0));
        assert!(filter_at(f, q, ty, slope, 200.0) > 0.0 && filter_at(f, q, ty, slope, 50.0) < -40.0);
    }

    #[test]
    fn saturation_modulation_crush_and_width() {
        let s = picture(kind_of("Fx|Distortion", "Decapitator"), &[p("Drive", "6.5 dB"), p("Style", "A"), p("Output", "-3 dB"), p("Mix", "100 %")], "Decapitator", 120.0);
        assert!(matches!(&s, Some(Picture::Sat { drive, hard: false, knobs }) if *drive == 6.5 && knobs.len() == 4), "{s:?}");
        assert!(matches!(picture(Some(Kind::Sat), &[p("Drive", "50 %")], "Hard Clipper", 120.0), Some(Picture::Sat { drive, hard: true, .. }) if drive == 12.0));
        let ch = picture(kind_of("", "Chorus"), &[p("Rate", "0.50 Hz"), p("Depth", "70 %"), p("Feedback", "35 %"), p("Mix", "50 %")], "Chorus", 120.0);
        assert!(matches!(ch, Some(Picture::Lfo { what: Lfo::Mod, hz: Some(hz), depth, approx: false, .. }) if hz == 0.5 && near(depth, 0.7, 0.01)));
        let pan = picture(kind_of("", "PanMan Auto-Pan"), &[p("Rate", "1/8"), p("Depth", "80 %")], "PanMan Auto-Pan", 120.0);
        assert!(matches!(pan, Some(Picture::Lfo { what: Lfo::Pan, hz: None, beats: Some(b), .. }) if b == 0.5), "{pan:?}");
        assert!(matches!(picture(kind_of("", "Tremolo"), &[p("Speed", "4.0 Hz"), p("Depth", "50 %")], "Tremolo", 120.0), Some(Picture::Lfo { what: Lfo::Trem, .. })));
        let cr = picture(kind_of("", "Bitcrusher"), &[p("Bits", "3"), p("Downsample", "3400 Hz"), p("Mix", "60 %")], "Bitcrusher", 120.0);
        assert!(matches!(cr, Some(Picture::Crush { bits: Some(b), hz: Some(hz), .. }) if b == 3.0 && hz == 3400.0), "{cr:?}");
        let wd = picture(kind_of("", "Stereo Imager"), &[p("Width", "140 %"), p("Bass Mono", "120 Hz")], "Stereo Imager", 120.0);
        assert!(matches!(wd, Some(Picture::Width { width, approx: false, .. }) if near(width, 1.4, 0.01)), "{wd:?}");
    }

    #[test]
    fn compressors_and_gates_show_their_main_knobs() {
        let ps = [p("Threshold", "-20.0 dB"), p("Ratio", "4.0:1"), p("Attack", "10 ms"), p("Release", "100 ms"), p("Makeup", "3.0 dB")];
        let Some(Picture::Dyn { th, ratio, approx, knobs, gate, mk }) = picture(kind_of("", "Bus Comp"), &ps, "Bus Comp", 120.0) else { panic!("a curve") };
        assert_eq!((th, ratio, approx, gate, mk), (-20.0, 4.0, false, false, 3.0));
        assert_eq!(names(&knobs), ["Threshold", "Ratio", "Attack", "Release"]);
        let no_ratio = picture(Some(Kind::Dyn), &[p("Threshold", "-30 dB"), p("Head Room", "5 dB"), p("Master Gain", "0 dB")], "", 120.0);
        assert!(matches!(no_ratio, Some(Picture::Dyn { approx: true, ratio, .. }) if ratio == 4.0));
        let ps = [p("Threshold", "-40 dB"), p("Attack", "0.5 ms"), p("Hold", "20 ms"), p("Release", "120 ms")];
        let Some(Picture::Dyn { gate, approx, knobs, .. }) = picture(kind_of("", "Noise Gate"), &ps, "Noise Gate", 120.0) else { panic!("a curve") };
        assert!(gate && !approx);
        assert_eq!(names(&knobs), ["Threshold", "Attack", "Hold", "Release"]);
        assert!(matches!(picture(None, &[p("Threshold", "-10 dB"), p("Attack", "5 ms")], "", 120.0), Some(Picture::Dyn { .. })));
    }

    #[test]
    fn delays_in_seconds_or_synced_beats_and_reverb_tails() {
        let clap = picture(kind_of("audio-effect|delay|stereo", "Test CLAP Delay"), &[p("Delay", "1.000 s")], "", 120.0);
        assert!(matches!(clap, Some(Picture::Delay { seconds: Some(s), beats: None, .. }) if s == 1.0), "{clap:?}");
        let ps = [pv("Sync", "On", 1.0, 2), p("Time", "1/8 D"), p("Feedback", "45 %"), p("Mix", "30 %")];
        let sync = picture(Some(Kind::Delay), &ps, "", 120.0);
        assert!(matches!(sync, Some(Picture::Delay { beats: Some(b), fb, mix, .. }) if b == 0.75 && near(fb, 0.45, 0.01) && near(mix, 0.3, 0.01)), "{sync:?}");
        let ps = [p("Dry/Wet Mix", "30 %"), p("Small Size", "0.05 s"), p("Pre-Delay", "25 ms"), p("Decay Time at 0 Hz", "2.5 s")];
        let verb = picture(kind_of("Reverb", "AUMatrixReverb"), &ps, "", 120.0).unwrap();
        assert!(matches!(verb, Picture::Reverb { decay, pre, .. } if decay == 2.5 && near(pre, 0.025, 0.01)) && verb.approx(), "{verb:?}");
    }

    #[test]
    fn plug_ins_the_pictures_dont_describe_keep_their_knobs() {
        assert!(picture(kind_of("Fx", "Grit Box"), &[p("Drive", "40 %"), p("Tone", "55 %")], "Grit Box", 120.0).is_none());
        assert!(picture(Some(Kind::Eq), &[p("Low", "+2 dB"), p("High", "-1 dB")], "", 120.0).is_none());
    }

    #[test]
    fn de_essers_and_de_noisers() {
        let ds = picture(Some(Kind::Deess), &[p("Threshold", "-30.0 dB"), p("Frequency", "6.5 kHz"), p("Range", "6 dB")], "DeEsser", 120.0);
        assert!(matches!(ds, Some(Picture::Deess { f, lo, hi, th: Some(th), approx: false, .. }) if near(f, 6500.0, 0.01) && lo < 6500.0 && hi == 20000.0 && th == -30.0), "{ds:?}");
        let dp = picture(Some(Kind::Deess), &[p("Sensitivity", "50 %")], "DePlosive: Dialogue", 120.0);
        assert!(matches!(dp, Some(Picture::Deess { plosive: true, f, lo, approx: true, .. }) if f == 150.0 && lo == 20.0), "{dp:?}");
        let dn = picture(Some(Kind::Denoise), &[p("Reduction", "12 dB"), p("Threshold", "-3 dB"), p("Ambience", "20 %")], "Voice De-noise", 120.0);
        assert!(matches!(&dn, Some(Picture::Denoise { amount: Some(a), knobs }) if a == "Reduce 12 dB" && knobs.len() == 3), "{dn:?}");
        assert!(matches!(picture(Some(Kind::Denoise), &[p("Strength", "5")], "dxRevive", 120.0), Some(Picture::Denoise { .. })));
    }

    #[test]
    fn knob_labels_are_short_and_drop_the_band() {
        let s: Vec<String> = ["Band 2 Frequency", "Band 2 Gain", "Band 2 Q", "Threshold", "Dry/Wet Mix", "Decay Time at 0 Hz", "Output Level"].map(short_name).into();
        assert_eq!(s, ["Freq", "Gain", "Q", "Thresh", "Mix", "Decay", "Output"]);
    }
}
