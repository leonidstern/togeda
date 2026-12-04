//! What a test or an agent can press, by name (Leo 2026-12-04, option 2 of the agentic UI testing page: "steps by
//! name, not by points"). While `shots` records (`set_recording`), every kit control and every painted control with an
//! accessible name (`kit::access::Spot`) notes where it was drawn this frame under the words a person reads on it, and
//! the timeline adds its own parts (clips, track headers and lanes, bar lines); `shots` steps then say `click:@Split`
//! or `drag:@clip:Bass|name>@lane:Keys|9` instead of points, so a layout change doesn't break every script. In the app
//! nothing is recorded: the check is one thread-local read a control.
use gpui::{Bounds, Pixels, Stateful, Div, prelude::*};
use std::cell::{Cell, RefCell};

/// One thing that can be pressed: its name, what kind it is and where it was drawn (window points).
#[derive(Clone, Debug, PartialEq)]
pub struct Target { pub name: String, pub kind: &'static str, pub x: f32, pub y: f32, pub w: f32, pub h: f32 }

impl Target {
    pub fn new(name: impl Into<String>, kind: &'static str, x: f32, y: f32, w: f32, h: f32) -> Target {
        Target { name: name.into(), kind, x, y, w, h }
    }
    pub fn center(&self) -> (f32, f32) { (self.x + self.w / 2.0, self.y + self.h / 2.0) }
    /// "Split [button] 812,12 24x20".
    pub fn text(&self) -> String { format!("{} [{}] {:.0},{:.0} {:.0}x{:.0}", self.name, self.kind, self.x, self.y, self.w, self.h) }
}

thread_local! {
    static RECORDING: Cell<bool> = const { Cell::new(false) };
    static DRAWN: RefCell<Vec<Target>> = const { RefCell::new(Vec::new()) };
}

/// `shots` turns recording on for its window's thread; the app never does.
pub fn set_recording(on: bool) { RECORDING.with(|r| r.set(on)); }
pub fn recording() -> bool { RECORDING.with(|r| r.get()) }
/// Forgets what was drawn (before a frame that draws everything again).
pub fn clear() { DRAWN.with(|d| d.borrow_mut().clear()); }
/// What was drawn since the last `clear`, in drawing order (later ones are on top).
pub fn drawn() -> Vec<Target> { DRAWN.with(|d| d.borrow().clone()) }

/// Notes `d` under `name` where it is drawn, while recording; otherwise `d` unchanged. The note is an absolute child
/// that fills `d` and paints nothing, so it never moves or covers anything.
pub fn mark(d: Stateful<Div>, name: &str, kind: &'static str) -> Stateful<Div> {
    if !recording() || name.is_empty() { return d; }
    let name = name.to_string();
    d.child(gpui::canvas(move |b: Bounds<Pixels>, _, _| {
        DRAWN.with(|v| v.borrow_mut().push(Target::new(name.clone(), kind, b.origin.x.into(), b.origin.y.into(), b.size.width.into(), b.size.height.into())));
    }, |_, _, _, _| {}).absolute().top_0().left_0().size_full())
}

/// The target `want` names among `all`: exact name first, then the same name in any case, then a name that starts
/// with it; `Name#2` picks the second of several. Only targets with some size and inside the window (`w`, `h`) count;
/// of several the last drawn is on top, but `#n` counts in drawing order.
pub fn find<'a>(all: &'a [Target], want: &str, w: f32, h: f32) -> Result<&'a Target, String> {
    let (name, nth) = match want.rsplit_once('#') {
        Some((n, k)) if k.parse::<usize>().is_ok_and(|k| k >= 1) => (n, k.parse::<usize>().unwrap()),
        _ => (want, 0),
    };
    let shown: Vec<&Target> = all.iter().filter(|t| t.w > 0.5 && t.h > 0.5 && t.x < w && t.y < h && t.x + t.w > 0.0 && t.y + t.h > 0.0).collect();
    let lower = name.to_lowercase();
    let tries: [&dyn Fn(&Target) -> bool; 3] = [&|t| t.name == name, &|t| t.name.to_lowercase() == lower, &|t| t.name.to_lowercase().starts_with(&lower)];
    for f in tries {
        let hits: Vec<&&Target> = shown.iter().filter(|t| f(t)).collect();
        if hits.is_empty() { continue; }
        return match nth {
            0 => Ok(hits.last().unwrap()),
            k => hits.get(k - 1).map(|t| **t).ok_or_else(|| format!("@{want}: only {} named {name}", hits.len())),
        };
    }
    // Not there: the nearest names, so the script's author (or the agent) sees what is.
    let mut near: Vec<&str> = shown.iter().map(|t| t.name.as_str()).filter(|n| words_meet(n, name)).collect();
    near.dedup();
    near.truncate(8);
    Err(if near.is_empty() { format!("@{want}: nothing by that name on screen (`targets` lists what is)") } else { format!("@{want}: nothing by that name on screen; near: {}", near.join(", ")) })
}

/// What looks wrong among the controls drawn (option 6 of the agentic UI testing page, the `looks` line of `shots`'s
/// state): one partly past the window's edge, two that overlap (a press there is a guess), one under 10 points either
/// way (too small to hit). Words, timeline parts and a control inside another (a field's button) don't count.
pub fn problems(all: &[Target], w: f32, h: f32) -> Vec<String> {
    let is_control = |t: &&Target| matches!(t.kind, "control" | "button" | "switch" | "slider" | "meter") && t.w > 0.5 && t.h > 0.5;
    let shown: Vec<&Target> = all.iter().filter(is_control).filter(|t| t.x < w && t.y < h && t.x + t.w > 0.0 && t.y + t.h > 0.0).collect();
    let mut out = vec![];
    for t in &shown {
        let over = [(t.x + t.w - w, "right"), (t.y + t.h - h, "bottom"), (-t.x, "left"), (-t.y, "top")];
        if let Some((by, edge)) = over.iter().copied().filter(|(by, _)| *by > 1.0).max_by(|a, b| a.0.total_cmp(&b.0)) {
            out.push(format!("outside {}: past the {edge} edge by {by:.0}px", t.text()));
        }
        // A meter shows; it isn't pressed, so a thin one is fine.
        if t.kind != "meter" && (t.w < 10.0 || t.h < 10.0) { out.push(format!("tiny {}", t.text())); }
    }
    let inside = |a: &Target, b: &Target| a.x >= b.x - 0.5 && a.y >= b.y - 0.5 && a.x + a.w <= b.x + b.w + 0.5 && a.y + a.h <= b.y + b.h + 0.5;
    for (i, a) in shown.iter().enumerate() {
        for b in &shown[i + 1..] {
            let (ox, oy) = ((a.x + a.w).min(b.x + b.w) - a.x.max(b.x), (a.y + a.h).min(b.y + b.h) - a.y.max(b.y));
            if ox > 2.0 && oy > 2.0 && !inside(a, b) && !inside(b, a) {
                out.push(format!("overlap {} and {}: {ox:.0}x{oy:.0}px", a.text(), b.text()));
            }
        }
    }
    out
}

fn words_meet(a: &str, b: &str) -> bool {
    let (a, b) = (a.to_lowercase(), b.to_lowercase());
    a.contains(&b) || b.contains(&a) || b.split(|c: char| !c.is_alphanumeric()).filter(|w| w.len() > 2).any(|w| a.contains(w))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn t(n: &str, x: f32) -> Target { Target::new(n, "button", x, 0.0, 10.0, 10.0) }

    #[test]
    fn controls_past_the_edge_overlapping_or_too_small_are_named() {
        let mut all = vec![t("Split", 0.0), t("Solo", 95.0), t("Mute", 40.0), t("Arm", 45.0), Target::new("Dot", "button", 70.0, 0.0, 6.0, 6.0)];
        all.push(Target::new("Out", "button", 0.0, 20.0, 40.0, 10.0));
        all.push(Target::new("Out menu", "button", 30.0, 20.0, 10.0, 10.0)); // inside Out: a field's own button
        all.push(Target::new("Bass", "words", 41.0, 0.0, 10.0, 10.0)); // words don't count
        let p = problems(&all, 100.0, 100.0);
        assert!(p.iter().any(|l| l.starts_with("outside Solo") && l.contains("right edge by 5px")), "{p:?}");
        assert!(p.iter().any(|l| l.starts_with("overlap Mute") && l.contains("and Arm")), "{p:?}");
        assert!(p.iter().any(|l| l.starts_with("tiny Dot")), "{p:?}");
        assert_eq!(p.len(), 3, "a control inside another, and words, are fine: {p:?}");
    }

    #[test]
    fn a_name_finds_its_control_and_hash_picks_one_of_several() {
        let all = vec![t("Split", 0.0), t("Solo", 20.0), t("Solo", 40.0), t("Show Chat", 60.0), t("Gone", 2000.0)];
        assert_eq!(find(&all, "Split", 100.0, 100.0).unwrap().x, 0.0);
        assert_eq!(find(&all, "solo", 100.0, 100.0).unwrap().x, 40.0, "any case; the last drawn is on top");
        assert_eq!(find(&all, "Solo#1", 100.0, 100.0).unwrap().x, 20.0);
        assert!(find(&all, "Solo#3", 100.0, 100.0).is_err());
        assert_eq!(find(&all, "Show", 100.0, 100.0).unwrap().name, "Show Chat", "a name's start");
        let e = find(&all, "Gone", 100.0, 100.0).unwrap_err();
        assert!(e.contains("nothing by that name"), "off the window doesn't count: {e}");
        let e = find(&all, "Chat", 100.0, 100.0).map(|_| ()).unwrap_err();
        assert!(e.contains("near: Show Chat"), "{e}");
    }
}
