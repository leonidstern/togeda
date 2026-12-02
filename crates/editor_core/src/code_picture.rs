//! An animated .svg or an .html page as the picture (web arrange/codeInfo.ts readCode, Leo 2026-11-29 recs 14-17; kept
//! in the native app, Leo 2026-12-02 "Draw them in a hidden web view"): what its text says about its length, size,
//! frame rate and cut marks. Plain text matching, as the web and the command line read it.
use std::collections::HashMap;

/// The largest code picture kept in a project: 2 MB of text.
pub const CODE_MAX: usize = 2_000_000;

#[derive(Clone, Debug, PartialEq)]
pub struct CodeInfo { pub kind: &'static str, pub dur: f64, pub w: u32, pub h: u32, pub fps: f64, pub cuts: Vec<f64> }

/// An .svg or .html (.htm) file name (a cut list is made by agents, `togeda video`).
pub fn is_code_name(name: &str) -> bool {
    let n = name.to_lowercase();
    n.ends_with(".svg") || n.ends_with(".html") || n.ends_with(".htm")
}

fn num(v: Option<&str>) -> Option<f64> { v.and_then(|v| v.trim().parse::<f64>().ok()).filter(|n| n.is_finite() && *n > 0.0) }

/// Each start tag `<name …>`'s attributes, names in lower case.
fn tags(text: &str, name: &str) -> Vec<HashMap<String, String>> {
    let lower = text.to_ascii_lowercase();
    let open = format!("<{}", name.to_ascii_lowercase());
    let mut out = vec![];
    let mut from = 0;
    while let Some(i) = lower[from..].find(&open) {
        let at = from + i + open.len();
        from = at;
        if lower[at..].chars().next().is_some_and(|c| c.is_alphanumeric() || c == '_' || c == '-' || c == ':') { continue; }
        let end = text[at..].find('>').map_or(text.len(), |e| at + e);
        out.push(attrs(&text[at..end]));
        from = end;
    }
    out
}

fn attrs(s: &str) -> HashMap<String, String> {
    let mut out = HashMap::new();
    let b: Vec<char> = s.chars().collect();
    let mut i = 0;
    while i < b.len() {
        while i < b.len() && !(b[i].is_alphanumeric() || b[i] == '_' || b[i] == ':' || b[i] == '-') { i += 1; }
        let k0 = i;
        while i < b.len() && (b[i].is_alphanumeric() || b[i] == '_' || b[i] == ':' || b[i] == '-') { i += 1; }
        let key: String = b[k0..i].iter().collect::<String>().to_lowercase();
        while i < b.len() && b[i].is_whitespace() { i += 1; }
        if i >= b.len() || b[i] != '=' { continue; }
        i += 1;
        while i < b.len() && b[i].is_whitespace() { i += 1; }
        let val: String = if i < b.len() && (b[i] == '"' || b[i] == '\'') {
            let q = b[i];
            let v0 = i + 1;
            i = v0;
            while i < b.len() && b[i] != q { i += 1; }
            let v = b[v0..i.min(b.len())].iter().collect();
            i += 1;
            v
        } else {
            let v0 = i;
            while i < b.len() && !b[i].is_whitespace() && b[i] != '>' { i += 1; }
            b[v0..i].iter().collect()
        };
        if !key.is_empty() { out.insert(key, val); }
    }
    out
}

/// Seconds from a SMIL clock value: "2s", "500ms", "1.5min", "0:01:30", plain seconds.
fn clock(v: Option<&String>) -> Option<f64> {
    let v = v?.trim();
    for (unit, k) in [("ms", 0.001), ("min", 60.0), ("h", 3600.0), ("s", 1.0)] {
        if let Some(n) = v.strip_suffix(unit) { return n.trim().parse::<f64>().ok().filter(|n| *n >= 0.0).map(|n| n * k); }
    }
    if let Ok(n) = v.parse::<f64>() { return (n >= 0.0).then_some(n); }
    let p: Vec<&str> = v.split(':').collect();
    let n: Vec<f64> = p.iter().filter_map(|x| x.trim().parse().ok()).collect();
    match (p.len(), n.len()) { (2, 2) => Some(n[0] * 60.0 + n[1]), (3, 3) => Some(n[0] * 3600.0 + n[1] * 60.0 + n[2]), _ => None }
}

/// The longest SMIL animation when every one ends; None when one repeats forever or none does.
fn smil_end(text: &str) -> Option<f64> {
    let mut end: f64 = 0.0;
    for name in ["animate", "animateTransform", "animateMotion", "set"] {
        for a in tags(text, name) {
            if a.get("repeatcount").map(String::as_str) == Some("indefinite") || a.get("repeatdur").map(String::as_str) == Some("indefinite") { continue; }
            if let Some(d) = clock(a.get("dur")) { end = end.max(clock(a.get("begin")).unwrap_or(0.0) + d * num(a.get("repeatcount").map(String::as_str)).unwrap_or(1.0)); }
        }
    }
    (end > 0.0).then_some(end)
}

/// Reads a code picture: `<meta name="togeda:duration|fps|size|cuts">`, or data-duration, data-fps, data-size and
/// data-cuts on the root; an SVG's size from its viewBox or width and height; a length from SMIL that ends, else 30 s.
pub fn read_code(name: &str, text: &str) -> Result<CodeInfo, String> {
    if text.len() > CODE_MAX { return Err(format!("it's {:.1} MB of text, and a code picture can be at most 2 MB", text.len() as f64 / 1e6)); }
    let kind = if name.to_lowercase().ends_with(".svg") { "svg" } else { "html" };
    let svg = tags(text, "svg").into_iter().next();
    if kind == "svg" && svg.is_none() { return Err("it isn't an SVG file".into()); }
    let root = if kind == "svg" { svg.clone().unwrap_or_default() } else { tags(text, "html").into_iter().next().unwrap_or_default() };
    let metas: HashMap<String, String> = tags(text, "meta").into_iter()
        .filter_map(|m| Some((m.get("name")?.strip_prefix("togeda:")?.to_string(), m.get("content").cloned().unwrap_or_default()))).collect();
    let get = |n: &str| metas.get(n).cloned().or_else(|| root.get(&format!("data-{n}")).cloned()).or_else(|| svg.as_ref().and_then(|s| s.get(&format!("data-{n}")).cloned()));
    let (mut w, mut h) = (0.0, 0.0);
    if let Some(s) = get("size") {
        if let Some((a, b)) = s.split_once(['x', '×']) { if let (Ok(a), Ok(b)) = (a.trim().parse::<f64>(), b.trim().parse::<f64>()) { (w, h) = (a, b); } }
    }
    if w <= 0.0 && let Some(svg) = &svg {
        let vb: Vec<f64> = svg.get("viewbox").map(|v| v.split([' ', ',']).filter(|x| !x.is_empty()).filter_map(|x| x.parse().ok()).collect()).unwrap_or_default();
        if vb.len() == 4 && vb[2] > 0.0 && vb[3] > 0.0 { (w, h) = (vb[2], vb[3]); } else {
            w = num(svg.get("width").map(|v| v.trim_end_matches("px"))).unwrap_or(0.0);
            h = num(svg.get("height").map(|v| v.trim_end_matches("px"))).unwrap_or(0.0);
        }
    }
    if w <= 0.0 || h <= 0.0 { (w, h) = (1920.0, 1080.0); }
    let k = (4096.0 / w.max(h)).min(1.0);
    let (w, h) = (((w * k / 2.0).round() * 2.0).max(2.0) as u32, ((h * k / 2.0).round() * 2.0).max(2.0) as u32);
    let dur = num(get("duration").as_deref()).or_else(|| smil_end(text)).unwrap_or(30.0).min(86400.0);
    let fps = num(get("fps").as_deref()).unwrap_or(30.0).clamp(10.0, 120.0);
    let mut cuts: Vec<f64> = get("cuts").map(|v| v.split([' ', ',', '\n', '\t']).filter_map(|x| x.parse().ok()).filter(|x: &f64| x.is_finite() && *x > 0.0 && *x < dur).collect()).unwrap_or_default();
    cuts.sort_by(f64::total_cmp);
    Ok(CodeInfo { kind, dur, w, h, fps, cuts })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reads_what_a_page_says() {
        let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1280 720" data-cuts="2 4.5"><rect><animate attributeName="x" dur="2s" begin="1s" repeatCount="3"/></rect></svg>"#;
        assert_eq!(read_code("a.svg", svg).unwrap(), CodeInfo { kind: "svg", dur: 7.0, w: 1280, h: 720, fps: 30.0, cuts: vec![2.0, 4.5] });
        let html = r#"<html><head><meta name="togeda:duration" content="12"><meta name="togeda:size" content="1920x1080"><meta name="togeda:fps" content="25"></head><body></body></html>"#;
        assert_eq!(read_code("b.html", html).unwrap(), CodeInfo { kind: "html", dur: 12.0, w: 1920, h: 1080, fps: 25.0, cuts: vec![] });
        assert_eq!(read_code("c.html", "<p>hi</p>").unwrap().dur, 30.0);
        assert!(read_code("d.svg", "<p>no</p>").is_err());
        let forever = r#"<svg width="400px" height="300"><animate dur="1s" repeatCount="indefinite"/></svg>"#;
        let r = read_code("e.svg", forever).unwrap();
        assert_eq!((r.w, r.h, r.dur), (400, 300, 30.0));
        assert!(is_code_name("X.HTM") && !is_code_name("x.mov"));
    }
}
