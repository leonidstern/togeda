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
pub struct Target { pub name: String, pub kind: &'static str, pub x: f32, pub y: f32, pub w: f32, pub h: f32, pub cut: bool }

impl Target {
    pub fn new(name: impl Into<String>, kind: &'static str, x: f32, y: f32, w: f32, h: f32) -> Target {
        Target { name: name.into(), kind, x, y, w, h, cut: false }
    }
    pub fn center(&self) -> (f32, f32) { (self.x + self.w / 2.0, self.y + self.h / 2.0) }
    /// "Split [button] 812,12 24x20".
    pub fn text(&self) -> String { format!("{} [{}] {:.0},{:.0} {:.0}x{:.0}", self.name, self.kind, self.x, self.y, self.w, self.h) }
}

thread_local! {
    static RECORDING: Cell<bool> = const { Cell::new(false) };
    static DRAWN: RefCell<Vec<Target>> = const { RefCell::new(Vec::new()) };
}

thread_local! {
    /// The visible boxes of the lists that scroll across (the device chain, the tab strip, the Clip View's row): words
    /// cut at their edges are scrolled away, not cut words (`cut_words`).
    static SCROLLS: RefCell<Vec<(f32, f32, f32, f32)>> = const { RefCell::new(Vec::new()) };
}

/// A child of a list that scrolls across: notes the box it shows, so words scrolled past its edge aren't taken for
/// cut words. Paints nothing; only while recording.
pub fn scroll_area() -> gpui::AnyElement {
    use gpui::{IntoElement, Styled};
    if !recording() { return gpui::Empty.into_any_element(); }
    gpui::canvas(move |_, window, _| {
        let m = window.content_mask().bounds;
        SCROLLS.with(|s| s.borrow_mut().push((m.origin.x.into(), m.origin.y.into(), m.size.width.into(), m.size.height.into())));
    }, |_, _, _, _| {}).absolute().top_0().left_0().size_0().into_any_element()
}
/// A box that scrolls across, noted from a canvas that paints it (the timeline's lanes: a clip's name scrolled past
/// their left edge is scrolled away, not cut; monkey 2026-12-10). Only while recording.
pub fn scroll_box(b: (f32, f32, f32, f32)) {
    if recording() { SCROLLS.with(|s| s.borrow_mut().push(b)); }
}
/// The scrolling lists' boxes drawn since the last `clear`.
pub fn scroll_areas() -> Vec<(f32, f32, f32, f32)> { SCROLLS.with(|s| s.borrow().clone()) }

thread_local! {
    /// Panels that take the mouse over what is drawn before them (the Chat and History, the picture window): their box
    /// and the targets drawn under them, from the end of the panel's last drawing (a frame may be drawn in two
    /// passes; a cached panel notes its own parts only once) to its start.
    static COVERS: RefCell<Vec<((f32, f32, f32, f32), usize, usize)>> = const { RefCell::new(Vec::new()) };
    static COVER_END: Cell<usize> = const { Cell::new(0) };
}

/// A child of a panel that `occlude`s: what was drawn before it under its box can't be pressed (a press lands on the
/// panel), so `shots` leaves those out (monkey 2026-12-04: a send knob under History was "dragged" and the press
/// undid every step from History's list). Paints nothing; only while recording.
pub fn cover() -> gpui::AnyElement { cover_from(false) }

/// `cover` for a layer over the whole window (a sheet: Export, Settings…): everything drawn before it is under it,
/// the panels' parts too (monkey 2026-12-04: the mixer's switches under Export read as overlapping its pop-ups).
pub fn cover_all() -> gpui::AnyElement { cover_from(true) }

fn cover_from(all: bool) -> gpui::AnyElement {
    use gpui::{IntoElement, Styled};
    if !recording() { return gpui::Empty.into_any_element(); }
    gpui::canvas(move |b: Bounds<Pixels>, _, _| {
        let n = DRAWN.with(|d| d.borrow().len());
        let from = if all { 0 } else { COVER_END.with(|e| e.get()).min(n) };
        COVERS.with(|c| c.borrow_mut().push(((b.origin.x.into(), b.origin.y.into(), b.size.width.into(), b.size.height.into()), from, n)));
    }, |_, _, _, _| {}).absolute().top_0().left_0().size_full().into_any_element()
}

/// The panel's last child, after `cover`: where its own parts end.
pub fn cover_end() -> gpui::AnyElement {
    use gpui::{IntoElement, Styled};
    if !recording() { return gpui::Empty.into_any_element(); }
    gpui::canvas(move |_, _, _| { let n = DRAWN.with(|d| d.borrow().len()); COVER_END.with(|e| e.set(n)); }, |_, _, _, _| {})
        .absolute().top_0().left_0().size_0().into_any_element()
}

/// What was drawn, without what a later panel covers.
pub fn uncovered() -> Vec<Target> {
    let all = drawn();
    let covers = COVERS.with(|c| c.borrow().clone());
    all.into_iter().enumerate().filter(|(i, t)| {
        let (cx, cy) = t.center();
        !covers.iter().any(|&((x, y, w, h), from, n)| *i >= from && *i < n && cx >= x && cx <= x + w && cy >= y && cy <= y + h)
    }).map(|(_, t)| t).collect()
}

thread_local! {
    /// A pop-up button's names: it is named by the option it shows ("Snap: Narrow"), so each option's name is the same
    /// control for coverage (`same_control`). First drawn wins.
    static ALIASES: RefCell<std::collections::HashMap<String, String>> = RefCell::new(std::collections::HashMap::new());
}

/// Notes that `names` are one control's (a pop-up button's options), while recording.
pub fn one_control(id: &str, names: &[String]) {
    if !recording() || names.is_empty() { return; }
    let canon = format!("pop-up {id}");
    ALIASES.with(|a| { let mut a = a.borrow_mut(); for n in names { a.entry(n.clone()).or_insert_with(|| canon.clone()); } });
}

/// The control `name` is, for coverage: a pop-up button's options are one.
pub fn same_control(name: &str) -> Option<String> { ALIASES.with(|a| a.borrow().get(name).cloned()) }

/// Whether a panel covers `t`'s middle (for parts drawn under every panel, the timeline's).
pub fn covered(t: &Target) -> bool {
    let (cx, cy) = t.center();
    COVERS.with(|c| c.borrow().iter().any(|&((x, y, w, h), _, _)| cx >= x && cx <= x + w && cy >= y && cy <= y + h))
}

/// `shots` turns recording on for its window's thread; the app never does.
pub fn set_recording(on: bool) { RECORDING.with(|r| r.set(on)); }
pub fn recording() -> bool { RECORDING.with(|r| r.get()) }
/// Forgets what was drawn (before a frame that draws everything again).
pub fn clear() { DRAWN.with(|d| d.borrow_mut().clear()); SCROLLS.with(|s| s.borrow_mut().clear()); COVERS.with(|c| c.borrow_mut().clear()); COVER_END.with(|e| e.set(0)); }
/// What was drawn since the last `clear`, in drawing order (later ones are on top).
pub fn drawn() -> Vec<Target> { DRAWN.with(|d| d.borrow().clone()) }

/// Notes `d` under `name` where it is drawn, while recording; otherwise `d` unchanged. The note is an absolute child
/// that fills `d` and paints nothing, so it never moves or covers anything.
pub fn mark(d: Stateful<Div>, name: &str, kind: &'static str) -> Stateful<Div> {
    if !recording() || name.is_empty() { return d; }
    let name = name.to_string();
    d.child(gpui::canvas(move |b: Bounds<Pixels>, window, _| {
        // Only the part a scroll or a clip shows: a list row scrolled out of view can't be pressed (monkey
        // 2026-12-04: Export's file rows below its list read as past the window's edge and under its Cancel).
        let whole = b;
        let b = b.intersect(&window.content_mask().bounds);
        if b.size.width <= gpui::px(0.0) || b.size.height <= gpui::px(0.0) { return; }
        // Mostly hidden (a clip leaves under 10 points of a control that has more): a press there is a guess, and it
        // isn't a tiny control (monkey 2026-12-04, a real project: a Chat row's More half under the panel's top).
        let ten = gpui::px(10.0); // ds-ok: the "tiny" check's size, not drawn
        if b != whole && ((b.size.width < ten && whole.size.width >= ten) || (b.size.height < ten && whole.size.height >= ten)) { return; }
        // `cut`: part of it scrolled or clipped away (its size on screen isn't its own; shots' `run:` jumps skip it).
        let mut t = Target::new(name.clone(), kind, b.origin.x.into(), b.origin.y.into(), b.size.width.into(), b.size.height.into());
        t.cut = b != whole;
        DRAWN.with(|v| v.borrow_mut().push(t));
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

/// Where to press `t`: its middle, or else the point of it nearest the middle that no control drawn after it (on top)
/// covers; an error naming the cover when all of it is under one (Main's strip over a Session View column scrolled
/// beneath it: the monkey pressed "Guitar pan" and reset Main's volume, 2026-12-04).
pub fn press_point(all: &[Target], t: &Target) -> Result<(f32, f32), String> {
    let is_control = |o: &Target| matches!(o.kind, "control" | "button" | "switch" | "slider" | "meter");
    let at = all.iter().rposition(|o| o == t).unwrap_or(0);
    let holds = |o: &Target, x: f32, y: f32| x >= o.x && x < o.x + o.w && y >= o.y && y < o.y + o.h;
    // A control inside `t` (a field's own button) or holding all of it (a row's backing) doesn't hide it.
    let hides = |o: &Target| is_control(o) && !(o.x >= t.x && o.y >= t.y && o.x + o.w <= t.x + t.w && o.y + o.h <= t.y + t.h)
        && !(t.x >= o.x && t.y >= o.y && t.x + t.w <= o.x + o.w && t.y + t.h <= o.y + o.h);
    let above: Vec<&Target> = all[at + 1..].iter().filter(|o| hides(o)).collect();
    let free = |x: f32, y: f32| !above.iter().any(|o| holds(o, x, y));
    let (cx, cy) = t.center();
    if free(cx, cy) { return Ok((cx, cy)); }
    let mut best: Option<(f32, (f32, f32))> = None;
    for i in 0..8 { for j in 0..8 {
        let (x, y) = (t.x + t.w * (i as f32 + 0.5) / 8.0, t.y + t.h * (j as f32 + 0.5) / 8.0);
        let d = (x - cx).powi(2) + (y - cy).powi(2);
        if free(x, y) && best.is_none_or(|b| d < b.0) { best = Some((d, (x, y))); }
    } }
    best.map(|b| b.1).ok_or_else(|| format!("@{}: covered by {}", t.name, above.iter().find(|o| holds(o, cx, cy)).map_or("another control", |o| o.name.as_str())))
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
    // An open pop-up floats over what is under it (the Audio menu over the picture's Conform…, a grid menu over the
    // picture window's buttons; monkey 2026-12-10): a control in it and one outside it don't overlap, one covers the other.
    let pops: Vec<&Target> = all.iter().filter(|t| t.kind == "popup").collect();
    let floats = |a: &Target, b: &Target| pops.iter().any(|p| inside(a, p) != inside(b, p));
    for (i, a) in shown.iter().enumerate() {
        for b in &shown[i + 1..] {
            let (ox, oy) = ((a.x + a.w).min(b.x + b.w) - a.x.max(b.x), (a.y + a.h).min(b.y + b.h) - a.y.max(b.y));
            if ox > 2.0 && oy > 2.0 && !inside(a, b) && !inside(b, a) && !floats(a, b) {
                out.push(format!("overlap {} and {}: {ox:.0}x{oy:.0}px", a.text(), b.text()));
            }
        }
    }
    out
}

/// A letter (or line icon) a frame drew, in window points: its box, the box it was clipped to and when it was drawn.
#[derive(Clone, Copy, Debug)]
pub struct Glyph { pub b: (f32, f32, f32, f32), pub mask: (f32, f32, f32, f32), pub order: u32 }

/// A solid fill a frame drew, in window points: the part shown, its whole box, and when it was drawn.
#[derive(Clone, Copy, Debug)]
pub struct Fill { pub shown: (f32, f32, f32, f32), pub whole: (f32, f32, f32, f32), pub order: u32 }

/// Words cut instead of shortened (the truncation rules, Leo 2026-12-07: a Bank preset on a plug-in card read
/// "…om The Next Ro…", clipped on both sides). A letter is cut when under 80% of its width shows (more than nothing)
/// while its height shows, either at its box's edge (`mask`) or under a solid fill drawn after it on its own line (a
/// section name under the next one's chip). A row scrolled half out of a list is a scroll, not a cut; so is a letter
/// at the window's edge (`w`, a timeline scrolled past it) or a scrolling list's (`scrolls`, `scroll_area`), one whose own box is cut at that edge too (a card or a
/// strip scrolled under the panel's edge) and one under a pop-up (a fill over 120x60 points also over it). The cut letters of one box are one finding per side, named by the smallest target holding the cut
/// ("Bass volume"), else by place. Words that end in "…" (`glyph::Fit`, `glyph::ellipsize`) never show in part, so
/// every finding is a bug.
pub fn cut_words(glyphs: &[Glyph], fills: &[Fill], scrolls: &[(f32, f32, f32, f32)], named: &[Target], w: f32) -> Vec<String> {
    use std::collections::BTreeMap;
    let mut cuts: BTreeMap<(i32, i32, i32, i32), Vec<(&'static str, f32, f32)>> = BTreeMap::new();
    let mut note = |key: (f32, f32, f32, f32), side: &'static str, px: f32, py: f32| {
        let k = (key.0.round() as i32, key.1.round() as i32, key.2.round() as i32, key.3.round() as i32);
        let v = cuts.entry(k).or_default();
        if !v.iter().any(|c| c.0 == side) { v.push((side, px, py)); }
    };
    for g in glyphs {
        let ((x, y, gw, gh), (mx, my, mw, mh)) = (g.b, g.mask);
        if gw < 2.0 || gh < 2.0 { continue; } // a dot, not a letter
        let (l, r) = (x.max(mx), (x + gw).min(mx + mw));
        let (t, b) = (y.max(my), (y + gh).min(my + mh));
        let (vw, vh) = (r - l, b - t);
        if vw <= 0.0 || vh < gh * 0.6 { continue; }
        let cy = y + gh / 2.0;
        if vw < gw * 0.8 {
            let (side, at) = if x < mx { ("left", mx) } else { ("right", mx + mw) };
            let scrolled = fills.iter().any(|f| f.whole.0 < at - 1.0 && f.whole.0 + f.whole.2 > at + 1.0 && f.whole.1 <= cy && f.whole.1 + f.whole.3 >= cy
                && (f.shown.0 - at).abs().min((f.shown.0 + f.shown.2 - at).abs()) < 1.0);
            let scrolled = scrolled || scrolls.iter().any(|a| ((a.0 - at).abs() < 1.0 || (a.0 + a.2 - at).abs() < 1.0) && a.1 <= cy && a.1 + a.3 >= cy);
            if at > 1.0 && at < w - 1.0 && !scrolled { note(g.mask, side, at, cy); }
            continue;
        }
        // Under a fill drawn later on its own line: part of the letter covered, part not.
        let over = |f: &(f32, f32, f32, f32)| f.0 < x + gw && f.0 + f.2 > x && f.1 < y + gh && f.1 + f.3 > y;
        // A line drawn over words (a sheet's edge, a fade's curve, the playhead over the bar numbers) crosses them, it
        // doesn't cut them (monkey 2026-12-10): only a fill wider and taller than 2 points covers part of a letter.
        let later: Vec<&(f32, f32, f32, f32)> = fills.iter().filter(|f| f.order > g.order).map(|f| &f.shown).filter(|f| over(f) && f.2 > 2.0 && f.3 > 2.0).collect();
        if later.iter().any(|f| f.2 > 120.0 && f.3 > 60.0) { continue; }
        if let Some(f) = later.iter().find(|f| f.1 <= cy && f.1 + f.3 >= cy && f.3 <= gh * 3.0) {
            let covered = (x + gw).min(f.0 + f.2) - x.max(f.0);
            if covered > gw * 0.2 && covered < gw * 0.95 {
                let side = if f.0 > x { "right" } else { "left" };
                note(**f, if side == "right" { "covered" } else { "covered-left" }, if side == "right" { f.0 } else { f.0 + f.2 }, cy);
            }
        }
    }
    cuts.into_iter().map(|((x, y, w, h), sides)| {
        let (px, py) = (sides[0].1, sides[0].2);
        let holder = named.iter().filter(|t| px >= t.x - 1.0 && px <= t.x + t.w + 1.0 && py >= t.y && py <= t.y + t.h)
            .min_by(|a, b| (a.w * a.h).total_cmp(&(b.w * b.h))).map(|t| format!(" in {}", t.name)).unwrap_or_default();
        if sides[0].0.starts_with("covered") {
            return format!("cut words{holder}: run under the {w}x{h} fill at {x},{y} (near {px:.0},{py:.0}) drawn after them, not ended in \u{2026}");
        }
        let ends = if sides.len() > 1 { "both ends".to_string() } else { format!("its {} end", sides[0].0) };
        format!("cut words{holder}: clipped at {ends} of a {w}x{h} box at {x},{y} (near {px:.0},{py:.0}), not ended in \u{2026}")
    }).collect()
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
    fn a_press_goes_to_the_part_of_a_control_nothing_drawn_over_it_covers() {
        let pan = Target::new("Guitar pan", "slider", 846.0, 181.0, 50.0, 22.0);
        let main = Target::new("Main volume", "slider", 832.0, 181.0, 50.0, 22.0);
        let (x, _) = press_point(&[pan.clone(), main.clone()], &pan).unwrap();
        assert!(x >= 882.0, "right of Main's fader, which is drawn on top: {x}");
        let all = [main.clone(), pan.clone()]; // Main under the pan: the middle is fine
        assert_eq!(press_point(&all, &pan).unwrap(), pan.center());
        let wide = Target::new("Main strip", "control", 800.0, 170.0, 200.0, 40.0);
        // Two controls drawn over it, each over half: no free point left.
        let halves = [pan.clone(), Target::new("Left", "slider", 840.0, 175.0, 32.0, 40.0), Target::new("Right", "slider", 870.0, 175.0, 40.0, 40.0)];
        assert!(press_point(&halves, &pan).unwrap_err().contains("covered by"), "{:?}", press_point(&halves, &pan));
        assert_eq!(press_point(&[pan.clone(), wide], &pan).unwrap(), pan.center(), "a control holding all of it is its backing");
    }

    #[test]
    fn words_clipped_at_a_box_edge_are_named_and_shortened_ones_are_not() {
        let mask = (100.0, 10.0, 60.0, 16.0);
        let g = |x: f32, y: f32| Glyph { b: (x, y, 7.0, 10.0), mask, order: 1 };
        let knob = Target::new("Bank", "slider", 100.0, 0.0, 60.0, 40.0);
        // Centered and too wide: letters cut at both edges ("…om The Next Ro…" with no "…").
        let p = cut_words(&[g(96.0, 12.0), g(104.0, 12.0), g(157.0, 12.0)], &[], &[], &[knob.clone()], 1000.0);
        // Its box cut at the same edge: a card scrolled under the panel's edge, not cut words.
        let card = Fill { shown: (140.0, 10.0, 20.0, 16.0), whole: (140.0, 10.0, 60.0, 16.0), order: 0 };
        assert!(cut_words(&[g(157.0, 12.0)], &[card], &[], &[], 1000.0).is_empty());
        assert_eq!(p.len(), 1, "{p:?}");
        assert!(p[0].starts_with("cut words in Bank") && p[0].contains("both ends"), "{p:?}");
        // Ended in "…" inside the box: nothing cut.
        assert!(cut_words(&[g(104.0, 12.0), g(150.0, 12.0)], &[], &[], &[knob.clone()], 1000.0).is_empty());
        // A row scrolled half out of its list is a scroll, not a cut; a letter wholly outside isn't drawn.
        assert!(cut_words(&[g(104.0, 4.0), g(170.0, 12.0)], &[], &[], &[], 1000.0).is_empty());
        // Cut at one end, with no target under it: named by place. At the window's edge it is a scroll.
        let p = cut_words(&[g(157.0, 12.0)], &[], &[], &[], 1000.0);
        assert_eq!(p, vec!["cut words: clipped at its right end of a 60x16 box at 100,10 (near 160,17), not ended in \u{2026}".to_string()]);
        assert!(cut_words(&[g(157.0, 12.0)], &[], &[], &[], 160.0).is_empty());
        // Or a scrolling list's edge (the device chain past the panel).
        assert!(cut_words(&[g(157.0, 12.0)], &[], &[(0.0, 0.0, 160.0, 40.0)], &[], 1000.0).is_empty());
    }

    #[test]
    fn words_run_under_the_next_chip_are_cut_and_under_a_pop_up_are_not() {
        let mask = (0.0, 0.0, 900.0, 36.0);
        let g = Glyph { b: (100.0, 12.0, 7.0, 10.0), mask, order: 1 };
        let f = |b: (f32, f32, f32, f32), order: u32| Fill { shown: b, whole: b, order };
        let chip = f((104.0, 8.0, 60.0, 18.0), 2);
        let p = cut_words(&[g], &[chip], &[], &[], 1000.0);
        assert!(p.len() == 1 && p[0].contains("run under the 60x18 fill"), "{p:?}");
        // The chip drawn first (under the letter), or a pop-up's body over it all: fine.
        assert!(cut_words(&[g], &[f((104.0, 8.0, 60.0, 18.0), 0)], &[], &[], 1000.0).is_empty());
        assert!(cut_words(&[g], &[chip, f((90.0, 0.0, 300.0, 200.0), 3)], &[], &[], 1000.0).is_empty());
        // A line over the words (a sheet's edge, a fade's curve, the playhead) crosses them: fine.
        assert!(cut_words(&[g], &[f((103.0, 16.0, 340.0, 1.0), 2)], &[], &[], 1000.0).is_empty());
        assert!(cut_words(&[g], &[f((103.0, 8.0, 2.0, 13.0), 2)], &[], &[], 1000.0).is_empty());
    }

    #[test]
    fn a_pop_up_floats_over_the_controls_under_it() {
        let all = vec![Target::new("Conform…", "control", 588.0, 529.0, 62.0, 16.0),
            Target::new("popup:audio-menu", "popup", 615.0, 300.0, 280.0, 400.0),
            Target::new("Try Native", "control", 621.0, 535.0, 61.0, 16.0)];
        assert!(problems(&all, 1000.0, 1000.0).is_empty());
        assert_eq!(problems(&all[..1].iter().chain(&all[2..]).cloned().collect::<Vec<_>>(), 1000.0, 1000.0).len(), 1, "no pop-up: an overlap");
    }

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
