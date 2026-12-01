//! The picture on a plug-in's card (web ui/pluginPicture.ts): our own drawing of what a well-known kind of plug-in does,
//! read from the plug-in's own parameter text so it matches its window ("-12.0 dB", "4:1"). Built here: the compressor's
//! and gate's transfer curve. A card with no picture keeps its knobs; Configure can pick "No picture".
//! Values come from the live parameter list (`applink::msg::Param`: name, unit, text).
use applink::msg::Param;

/// A number and its unit from a plug-in's text: "1.2 kHz" is 1200 Hz, "-6 dB", "250 ms" is 0.25 s.
pub fn parse(text: &str, unit: &str) -> Option<(f64, String)> {
    let t = text.replace('−', "-").replace(',', ".");
    let start = t.find(|c: char| c.is_ascii_digit() || c == '-')?;
    let rest = &t[start..];
    let end = rest.char_indices().skip(1).find(|(_, c)| !(c.is_ascii_digit() || *c == '.')).map_or(rest.len(), |(i, _)| i);
    let mut x: f64 = rest[..end].parse().ok()?;
    let word: String = rest[end..].trim_start().chars().take_while(|c| c.is_alphabetic() || matches!(c, '%' | ':' | '°')).collect();
    let mut u = if word.is_empty() { unit.to_lowercase() } else { word.to_lowercase() };
    if u == "k" || u == "khz" { x *= 1000.0; u = "hz".into(); }
    if u == "ms" { x /= 1000.0; u = "s".into(); }
    Some((x, u))
}

fn find<'a>(ps: &'a [Param], words: &[&str], not: &[&str]) -> Option<&'a Param> {
    ps.iter().find(|p| { let n = p.name.to_lowercase(); words.iter().any(|w| n.contains(w)) && !not.iter().any(|w| n.contains(w)) })
}
/// A level in dB from a parameter's text (a value only when its unit is dB or it has none).
fn db(p: Option<&Param>) -> Option<f64> {
    let p = p?;
    let (x, u) = parse(&p.text, &p.unit)?;
    (u.is_empty() || u == "db").then_some(x)
}

/// The kinds that have a picture here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind { Dyn }

pub const KINDS: [(&str, &str); 1] = [("dyn", "Compressor or gate")];

/// A compressor's or gate's curve: threshold and ratio in dB.
#[derive(Clone, Debug, PartialEq)]
pub struct Dyn { pub th: f64, pub ratio: f64, pub gate: bool, pub approx: bool }

impl Dyn {
    /// The output level for an input level (both dB).
    pub fn out(&self, i: f64) -> f64 {
        if self.gate { if i < self.th { -60.0 + (i + 60.0) * 0.15 } else { i } }
        else if i < self.th { i } else { self.th + (i - self.th) / self.ratio }
    }
    pub fn words(&self) -> String {
        if self.gate { format!("Gate: threshold {:.1} dB", self.th) } else { format!("Compressor curve: threshold {:.1} dB, ratio {:.1} to 1", self.th, self.ratio) }
    }
}

/// The picture a plug-in gets: from the kind Configure saved ("none" for no picture), else what its name and
/// parameters say (a threshold with a ratio or attack is a compressor's). None: it keeps its knobs.
pub fn dynamics(saved: Option<&str>, name: &str, ps: &[Param]) -> Option<Dyn> {
    if matches!(saved, Some(k) if k != "dyn") { return None; }
    let named = |w: &[&str]| find(ps, w, &[]).is_some();
    if saved.is_none() && !(named(&["thresh"]) && (named(&["ratio"]) || named(&["attack"]))) && !word_dyn(name) { return None; }
    let thp = find(ps, &["thresh"], &[]);
    let th = db(thp)?;
    let rp = find(ps, &["ratio"], &[]);
    let r = rp.and_then(|p| parse(&p.text, &p.unit));
    let gate = { let n = name.to_lowercase(); n.contains("gate") || n.contains("expander") } || (rp.is_none() && find(ps, &["hold", "floor", "range"], &[]).is_some());
    Some(Dyn { th, ratio: r.as_ref().map_or(4.0, |r| r.0.max(1.0)), gate, approx: r.is_none() && !gate })
}
fn word_dyn(name: &str) -> bool {
    let n = name.to_lowercase();
    ["compress", "limit", "gate", "expander", "dynamics"].iter().any(|w| n.contains(w))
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
    fn a_compressor_has_a_curve() {
        let d = dynamics(None, "Comp", &[p("Threshold", "-18.0 dB"), p("Ratio", "4.0:1"), p("Attack", "10 ms")]).unwrap();
        assert_eq!((d.th, d.ratio, d.gate), (-18.0, 4.0, false));
        assert_eq!(d.out(-30.0), -30.0);
        assert_eq!(d.out(-6.0), -15.0);
        assert!(dynamics(None, "Reverb", &[p("Decay", "2 s")]).is_none());
        assert!(dynamics(Some("none"), "Comp", &[p("Threshold", "-18.0 dB"), p("Ratio", "4:1")]).is_none());
        let g = dynamics(None, "Noise Gate", &[p("Threshold", "-40 dB"), p("Hold", "50 ms")]).unwrap();
        assert!(g.gate && g.out(-60.0) == -60.0 && g.out(-10.0) == -10.0);
    }
}
