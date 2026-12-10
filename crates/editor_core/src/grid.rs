//! The toolbar's Snap, grid and Nudge (web Toolbar.tsx SNAP and NUDGE lists, main.tsx `snapTicks`, `nudgeTicks`,
//! `stepSnap`, `toggleTriplet`, `toggleSnap`): which grid edits snap to, whether Snap is on, and how far the arrows
//! nudge. Beats everywhere (quarter notes). `Auto` is the grid that follows the zoom (`edit::grid_step`), the
//! native editor's way before the toolbar had a choice.

/// A tick, the finest place a free edit lands on (project::PPQ is 960).
const FINEST: f64 = 1.0 / 960.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Div {
    /// The grid that follows the zoom (Live's zoom-adaptive grid): its lines stay about the same distance apart on
    /// screen. The level is Live's Narrowest (-2), Narrow, Medium (0), Wide, Widest (2).
    Auto(i8),
    Bar,
    /// Several bars: 2, 4 or 8 (Live's fixed grid starts at 8 Bars).
    Bars(u32),
    /// 1/n of a whole note: 2, 4, 8, 16 or 32.
    N(u32),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Grid {
    pub div: Div,
    /// Three in the time of two (not for Bar).
    pub triplet: bool,
    pub on: bool,
    /// The grid of the other kind, kept for Fixed or Adaptive (Cmd+5 with Live keys): a fixed one while `div` follows
    /// the zoom, the zoom's level while `div` is fixed.
    pub other: Div,
}

/// The zoom-adaptive grid at Medium to start, as a new Live set (Leo 2026-12-02, Live's small details pick 3); 1/16
/// is the fixed grid Fixed or Adaptive goes to first.
impl Default for Grid { fn default() -> Self { Grid { div: Div::Auto(0), triplet: false, on: true, other: Div::N(16) } } }

use crate::ruler::Bars;

/// The fixed divisions, wide to narrow.
pub const DIVS: [u32; 5] = [2, 4, 8, 16, 32];

/// The fixed grids of several bars, wide to narrow (then Bar, then `DIVS`).
pub const BARS: [u32; 3] = [8, 4, 2];

/// Live's names for the adaptive levels, narrowest first.
const LEVELS: [&str; 5] = ["Narrowest", "Narrow", "Medium", "Wide", "Widest"];

/// The adaptive grid's step: the smallest of 1/16 beat .. 16 beats whose lines are at least this level's distance
/// apart (Medium 24 px, each level twice or half that).
pub fn adaptive_step(ppb: f64, level: i8) -> f64 {
    let px = 24.0 * 2f64.powi(level.clamp(-2, 2) as i32);
    let mut s = 1.0 / 16.0;
    while s * ppb < px && s < 16.0 { s *= 2.0; }
    s
}

/// Drawn grid lines never come closer than this (pt): a fixed grid finer than that shows every second line, and so on.
pub const MIN_LINE_PX: f64 = 6.0;
/// Bar lines never closer than this (pt): further out every second bar, every fourth… (the lanes' grid before).
pub const MIN_BAR_PX: f64 = 8.0;

/// `beat` on the grid's nearest line, counted from each bar line as `Grid::lines` draws them (so a 7/8 bar or a
/// signature change lines up with what is drawn); `step` is the snapping step in beats. A step of a bar or more lands
/// on bar lines that many bars apart, by bar number.
pub fn snap_in(bars: &Bars, beat: f64, step: f64) -> f64 {
    if !(step > 0.0) { return beat; }
    let (b0, len, _) = bars.bar_at(beat);
    if step < len - 1e-9 {
        let at = (b0 + ((beat - b0) / step).round() * step).min(b0 + len);
        let end = b0 + len; // a bar whose length isn't whole steps: its end line may be nearer than its last step
        return if (end - beat).abs() < (at - beat).abs() { end } else { at };
    }
    let n = (step / len).round().max(1.0) as i64;
    bars.bar_lines(beat - step - len, beat + step + len).into_iter()
        .filter(|(_, bar)| bar.rem_euclid(n) == 0)
        .map(|(b, _)| b)
        .min_by(|a, b| (a - beat).abs().total_cmp(&(b - beat).abs()))
        .unwrap_or(b0)
}

impl Grid {
    /// The grid's lines from `left` to `right` as the timeline draws them: (beat, a bar line). They are the lines edits
    /// snap to (Leo 2026-12-08, "it lands but grid is on zoom level invisible"), drawn with Snap off too as Live does;
    /// a grid finer than `MIN_LINE_PX` thins to every second line, bars closer than `MIN_BAR_PX` to every second bar.
    pub fn lines(&self, bars: &Bars, ppb: f64, left: f64, right: f64) -> Vec<(f64, bool)> {
        let mut out = vec![];
        if !(ppb > 0.0) || !(right >= left) || bars.runs.is_empty() { return out; }
        let g = Grid { on: true, ..*self };
        let shortest = bars.runs.iter().map(|r| r.len).fold(f64::INFINITY, f64::min);
        let mut every = if ppb * shortest >= MIN_BAR_PX { 1 } else { (MIN_BAR_PX / (ppb * shortest)).ceil() as i64 };
        let wide = g.step(ppb, shortest).unwrap_or(shortest);
        if wide >= shortest - 1e-9 {
            let n = (wide / shortest).round().max(1.0) as i64;
            every = n * ((every + n - 1) / n);
        }
        for (b, bar) in bars.bar_lines(left, right) {
            if bar.rem_euclid(every) == 0 && b >= left - 1e-9 && b <= right { out.push((b, true)); }
            if wide >= shortest - 1e-9 { continue; }
            let len = bars.bar_at(b + 1e-9).1;
            let mut sub = g.step(ppb, len).unwrap_or(len);
            while sub * ppb < MIN_LINE_PX && sub < len { sub *= 2.0; }
            let mut j = 1.0;
            while b + j * sub < b + len - 1e-6 {
                let x = b + j * sub;
                if x > right { break; }
                if x >= left { out.push((x, false)); }
                j += 1.0;
            }
        }
        out
    }
    /// The grid in beats at this zoom; None while Snap is off.
    pub fn step(&self, ppb: f64, beats_per_bar: f64) -> Option<f64> {
        if !self.on { return None; }
        let three = if self.triplet { 2.0 / 3.0 } else { 1.0 };
        Some(match self.div {
            Div::Auto(l) => adaptive_step(ppb, l) * three,
            Div::Bar => beats_per_bar,
            Div::Bars(n) => beats_per_bar * n as f64,
            Div::N(n) => 4.0 / n as f64 * three,
        })
    }
    /// What edits snap with: the grid, or a tick when Snap is off (so `edit::snap` leaves a place as it is).
    pub fn snap_step(&self, ppb: f64, beats_per_bar: f64) -> f64 { self.step(ppb, beats_per_bar).unwrap_or(FINEST) }
    /// What a drag snaps with, as in Live: Cmd held skips the grid while Snap is on and brings it back for that drag
    /// while Snap is off. None is free (Cmd with Snap on); Snap off without Cmd still rounds to a tick.
    pub fn drag_step(&self, cmd: bool, ppb: f64, beats_per_bar: f64) -> Option<f64> {
        match (self.on, cmd) {
            (true, false) => self.step(ppb, beats_per_bar),
            (true, true) => None,
            (false, false) => Some(FINEST),
            (false, true) => Grid { on: true, ..*self }.step(ppb, beats_per_bar),
        }
    }
    /// Narrow Grid and Widen Grid: one division along the list, or the adaptive grid a level denser or sparser (Live).
    pub fn narrower(mut self) -> Grid { self.shift(1) }
    pub fn wider(mut self) -> Grid { self.shift(-1) }
    fn shift(&mut self, d: i32) -> Grid {
        self.on = true;
        if let Div::Auto(l) = self.div {
            self.div = Div::Auto((l as i32 - d).clamp(-2, 2) as i8);
            return *self;
        }
        // Narrow and Widen walk Bar .. 1/32 (EDT-GRID-2); the grids of several bars are picked from the menus, and
        // Narrow from one goes to the bar.
        if let Div::Bars(_) = self.div { if d > 0 { self.div = Div::Bar; } return *self; }
        let at = match self.div { Div::N(n) => DIVS.iter().position(|x| *x == n).unwrap_or(3) as i32, _ => 0 };
        let to = match self.div {
            Div::Bar if d < 0 => return *self,
            Div::Bar => 1, // 1/4 is the first the narrower grid reaches from the bar
            _ => at + d,
        };
        if to < 0 { self.div = Div::Bar; } else { self.div = Div::N(DIVS[(to as usize).min(DIVS.len() - 1)]); }
        *self
    }
    /// Triplets on and off (the bar becomes 1/2 first, as the web does; the adaptive grid takes triplets as Live's).
    pub fn toggle_triplet(mut self) -> Grid {
        self.on = true;
        if matches!(self.div, Div::Bar | Div::Bars(_)) { self.div = Div::N(2); }
        self.triplet = !self.triplet;
        self
    }
    pub fn toggle_snap(mut self) -> Grid { self.on = !self.on; self }
    /// Fixed or Adaptive (Live's Cmd+5): back to the last grid of the other kind.
    pub fn toggle_adaptive(mut self) -> Grid {
        self.on = true;
        let other = match self.other {
            o @ Div::Auto(_) if !matches!(self.div, Div::Auto(_)) => o,
            o @ (Div::Bar | Div::Bars(_) | Div::N(_)) if matches!(self.div, Div::Auto(_)) => o,
            _ => if matches!(self.div, Div::Auto(_)) { Div::N(16) } else { Div::Auto(0) },
        };
        self.other = self.div;
        self.div = other;
        self
    }
    pub fn adaptive(&self) -> bool { matches!(self.div, Div::Auto(_)) }
    /// The pop-up's id: "auto" (Medium), "auto-1", "bar", "16", "8t" (Snap on or off is its own switch).
    pub fn id(&self) -> String { id_of(self.div, self.triplet) }
    pub fn with_id(mut self, id: &str) -> Option<Grid> {
        let (div, tr) = parse_id(id)?;
        if self.adaptive() != matches!(div, Div::Auto(_)) { self.other = self.div; }
        self.div = div;
        self.triplet = tr;
        Some(self)
    }
    pub fn label(&self) -> String { label_of(&self.id()) }
    /// Every grid the toolbar's Snap pop-up offers: Live's five adaptive levels, then Bar, 1/2 to 1/32T (the
    /// pop-up's last item, Off, is the toolbar's).
    pub fn options() -> Vec<(String, String)> {
        let mut v: Vec<(String, String)> = (-2..=2).map(|l| { let id = id_of(Div::Auto(l), false); let n = label_of(&id); (id, n) }).collect();
        for n in BARS { let id = id_of(Div::Bars(n), false); let name = label_of(&id); v.push((id, name)); }
        v.push(("bar".to_string(), "Bar".to_string()));
        for n in DIVS { for t in [false, true] { let id = format!("{n}{}", if t { "t" } else { "" }); v.push((id.clone(), label_of(&id))); } }
        v
    }
    pub fn to_json(&self) -> serde_json::Value { serde_json::json!({ "grid": self.id(), "on": self.on, "other": id_of(self.other, false) }) }
    pub fn from_json(v: &serde_json::Value) -> Grid {
        let g = Grid::default();
        let on = v.get("on").and_then(|x| x.as_bool()).unwrap_or(true);
        let mut g = v.get("grid").and_then(|x| x.as_str()).and_then(|s| g.with_id(s)).unwrap_or(g);
        if let Some((o, _)) = v.get("other").and_then(|x| x.as_str()).and_then(parse_id) { g.other = o; }
        g.on = on;
        g
    }
}

fn id_of(div: Div, triplet: bool) -> String {
    let t = if triplet { "t" } else { "" };
    match div { Div::Auto(0) => format!("auto{t}"), Div::Auto(l) => format!("auto{l}{t}"), Div::Bar => "bar".into(), Div::Bars(n) => format!("bar{n}"), Div::N(n) => format!("{n}{t}") }
}

fn parse_id(id: &str) -> Option<(Div, bool)> {
    if id == "bar" { return Some((Div::Bar, false)); }
    if let Some(n) = id.strip_prefix("bar") { let n: u32 = n.parse().ok()?; return BARS.contains(&n).then_some((Div::Bars(n), false)); }
    let (s, t) = id.strip_suffix('t').map_or((id, false), |n| (n, true));
    if let Some(l) = s.strip_prefix("auto") {
        let l: i8 = if l.is_empty() { 0 } else { l.parse().ok()? };
        return (-2..=2).contains(&l).then_some((Div::Auto(l), t));
    }
    let n: u32 = s.parse().ok()?;
    DIVS.contains(&n).then_some((Div::N(n), t))
}

fn label_of(id: &str) -> String {
    let t = id.ends_with('t') && !id.starts_with("bar");
    match parse_id(id) {
        Some((Div::Auto(l), _)) => format!("{}{}", LEVELS[(l + 2) as usize], if t { " T" } else { "" }),
        Some((Div::N(n), _)) => format!("1/{n}{}", if t { "T" } else { "" }),
        Some((Div::Bars(n), _)) => format!("{n} Bars"),
        _ => "Bar".into(),
    }
}

/// What the arrows move by (Pro Tools' Nudge): the grid, a note value, or a time.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Nudge {
    #[default]
    Grid,
    /// 1/16, 1/32 or 1/64 of a whole note.
    Note(u32),
    Ms(u32),
}

pub const NUDGES: [Nudge; 7] = [Nudge::Grid, Nudge::Note(16), Nudge::Note(32), Nudge::Note(64), Nudge::Ms(1), Nudge::Ms(10), Nudge::Ms(100)];

impl Nudge {
    /// One nudge in beats: `grid` is the grid's step, `bpm` turns milliseconds into beats.
    pub fn beats(self, grid: f64, bpm: f64) -> f64 {
        match self {
            Nudge::Grid => grid,
            Nudge::Note(n) => 4.0 / n as f64,
            Nudge::Ms(ms) => ms as f64 / 1000.0 * bpm.max(1.0) / 60.0,
        }
    }
    /// Whole grid steps (the playhead lands on the grid), as the web's `onGrid`.
    pub fn on_grid(self) -> bool { self == Nudge::Grid }
    pub fn id(self) -> String { match self { Nudge::Grid => "grid".into(), Nudge::Note(n) => n.to_string(), Nudge::Ms(m) => format!("{m}ms") } }
    pub fn from_id(s: &str) -> Option<Nudge> { NUDGES.into_iter().find(|n| n.id() == s) }
    pub fn label(self) -> String { match self { Nudge::Grid => "Grid".into(), Nudge::Note(n) => format!("1/{n}"), Nudge::Ms(m) => format!("{m} ms") } }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn drawn(g: Grid, bars: &Bars, ppb: f64, left: f64, right: f64) -> Vec<f64> { g.lines(bars, ppb, left, right).into_iter().map(|l| l.0).collect() }

    #[test]
    fn the_drawn_grid_is_the_grid_edits_snap_to_at_every_zoom() {
        let bars = Bars::steady(4.0);
        for id in ["auto-2", "auto-1", "auto", "auto1", "auto2", "autot", "bar", "bar2", "bar4", "bar8", "2", "4", "8", "16", "32", "8t", "16t"] {
            let g = Grid::default().with_id(id).unwrap();
            for ppb in [1.0, 3.0, 8.0, 18.0, 20.0, 32.0, 64.0, 100.0, 250.0, 600.0] {
                let step = g.snap_step(ppb, 4.0);
                // Only where the grid isn't thinned for being too dense (Live does the same).
                if step * ppb < MIN_LINE_PX || (step >= 4.0 && step * ppb < MIN_BAR_PX) { continue; }
                let lines = drawn(g, &bars, ppb, 0.0, 120.0);
                for k in 0..200 {
                    let beat = 44.0 + k as f64 * 0.1373;
                    let at = snap_in(&bars, beat, step);
                    assert!(lines.iter().any(|l| (l - at).abs() < 1e-6), "{id} at {ppb} px a beat: {beat} snaps to {at}, which isn't drawn");
                }
                for &l in lines.iter().filter(|l| **l > 44.0 && **l < 68.0) {
                    assert!((snap_in(&bars, l, step) - l).abs() < 1e-6, "{id} at {ppb}: drawn {l} isn't on the snap grid");
                }
            }
        }
    }

    #[test]
    fn zoomed_in_the_adaptive_grid_draws_the_sixteenths_it_snaps_to() {
        let bars = Bars::steady(4.0);
        // Bar 12 at 100 px a beat: Medium snaps to sixteenths (25 px), so they are drawn, not only the beats.
        assert_eq!(drawn(Grid::default(), &bars, 100.0, 44.0, 45.0), vec![44.0, 44.25, 44.5, 44.75, 45.0]);
        // At 20 px a beat Medium snaps every two beats: no line on the beats in between.
        assert_eq!(drawn(Grid::default(), &bars, 20.0, 44.0, 48.0), vec![44.0, 46.0, 48.0]);
        assert_eq!(snap_in(&bars, 45.2, Grid::default().snap_step(20.0, 4.0)), 46.0);
    }

    #[test]
    fn a_bar_grid_draws_bars_only_and_snap_off_still_draws_its_grid() {
        let bars = Bars::steady(4.0);
        let bar = Grid::default().with_id("bar").unwrap();
        assert_eq!(bar.lines(&bars, 100.0, 0.0, 8.0), vec![(0.0, true), (4.0, true), (8.0, true)]);
        let four = Grid::default().with_id("bar4").unwrap();
        assert_eq!(drawn(four, &bars, 10.0, 0.0, 40.0), vec![0.0, 16.0, 32.0]);
        let off = Grid::default().with_id("8").unwrap().toggle_snap();
        assert_eq!(drawn(off, &bars, 50.0, 0.0, 2.0), vec![0.0, 0.5, 1.0, 1.5, 2.0]);
    }

    #[test]
    fn odd_bars_count_their_grid_from_each_bar_line() {
        // 4/4 for a bar, then 7/8 (3.5 quarter notes): beats from 4.0, so the bar line at 7.5 is a line and 7.0 too.
        let bars = Bars { runs: vec![crate::ruler::Run { beat: 0.0, bar: 0, len: 4.0, step: 1.0 }, crate::ruler::Run { beat: 4.0, bar: 1, len: 3.5, step: 0.5 }] };
        let g = Grid::default().with_id("4").unwrap();
        assert_eq!(drawn(g, &bars, 40.0, 4.0, 11.0), vec![4.0, 5.0, 6.0, 7.0, 7.5, 8.5, 9.5, 10.5, 11.0]);
        assert_eq!(snap_in(&bars, 7.6, 1.0), 7.5, "the next bar's line, not 8.0");
        assert_eq!(snap_in(&bars, 7.3, 1.0), 7.5, "the bar's end is nearer than its last beat");
    }

    #[test]
    fn a_chosen_grid_is_the_step_whatever_the_zoom() {
        let g = Grid::default().with_id("8").unwrap();
        assert_eq!(g.step(1.0, 4.0), Some(0.5));
        assert_eq!(g.step(500.0, 4.0), Some(0.5));
        assert_eq!(Grid { div: Div::Auto(0), ..Grid::default() }.step(24.0, 4.0), Some(1.0)); // Auto follows the zoom
        assert_eq!(Grid { div: Div::Bar, ..g }.step(12.0, 3.0), Some(3.0));
    }

    #[test]
    fn triplets_are_two_thirds_and_snap_off_leaves_places_alone() {
        let t = Grid::default().with_id("8t").unwrap();
        assert!((t.step(10.0, 4.0).unwrap() - 1.0 / 3.0).abs() < 1e-12);
        let off = t.toggle_snap();
        assert_eq!(off.step(10.0, 4.0), None);
        assert!((crate::edit::snap(0.123456, off.snap_step(10.0, 4.0)) - 0.123456).abs() < 1.0 / 960.0); // within a tick
        assert!(off.toggle_snap().on);
    }

    #[test]
    fn grids_of_several_bars_are_kept_and_named() {
        let g = Grid::default().with_id("bar4").unwrap();
        assert_eq!(g.div, Div::Bars(4));
        assert_eq!(g.step(12.0, 4.0), Some(16.0), "four bars of 4/4");
        assert_eq!(g.label(), "4 Bars");
        assert_eq!(g.narrower().div, Div::Bar, "Narrow goes to the bar");
        assert_eq!(g.wider().div, Div::Bars(4), "Widen stays");
        assert_eq!(Grid::from_json(&g.to_json()).div, Div::Bars(4), "kept between launches");
        assert!(Grid::options().iter().any(|(id, n)| id == "bar8" && n == "8 Bars"));
    }
    #[test]
    fn narrow_and_widen_walk_the_list_and_stop_at_its_ends() {
        let g = Grid::default().with_id("16").unwrap();
        assert_eq!(g.narrower().div, Div::N(32));
        assert_eq!(g.narrower().narrower().div, Div::N(32));
        assert_eq!(g.wider().div, Div::N(8));
        let bar = Grid { div: Div::N(2), ..g }.wider();
        assert_eq!(bar.div, Div::Bar);
        assert_eq!(bar.wider().div, Div::Bar);
        assert_eq!(bar.narrower().div, Div::N(4));
        assert_eq!(Grid::default().narrower().div, Div::Auto(-1)); // the adaptive grid gets denser (Live)
        assert_eq!(Grid::default().wider().wider().wider().div, Div::Auto(2));
        assert!(Grid { on: false, ..g }.narrower().on, "choosing a grid turns Snap on");
    }

    #[test]
    fn the_triplet_key_flips_and_remembers_the_division() {
        let g = Grid::default().with_id("4").unwrap().toggle_triplet();
        assert_eq!(g.id(), "4t");
        assert_eq!(g.toggle_triplet().id(), "4");
        assert_eq!(Grid::default().toggle_triplet().id(), "autot");
        assert_eq!(Grid { div: Div::Bar, ..Grid::default() }.toggle_triplet().id(), "2t");
    }

    #[test]
    fn a_drag_with_cmd_skips_the_grid_or_brings_it_back() {
        let g = Grid::default().with_id("4").unwrap();
        assert_eq!(g.drag_step(false, 10.0, 4.0), Some(1.0));
        assert_eq!(g.drag_step(true, 10.0, 4.0), None, "Cmd with Snap on: free");
        let off = g.toggle_snap();
        assert_eq!(off.drag_step(true, 10.0, 4.0), Some(1.0), "Cmd with Snap off: the grid for this drag");
        assert_eq!(off.drag_step(false, 10.0, 4.0), Some(FINEST));
    }

    #[test]
    fn new_sets_start_adaptive_and_cmd_5_goes_back_and_forth() {
        let g = Grid::default();
        assert!(g.adaptive());
        assert_eq!(g.label(), "Medium");
        // Lines stay about 24 px apart: 1 beat at 24 px a beat, a bar at 6 px a beat.
        assert_eq!(g.step(24.0, 4.0), Some(1.0));
        assert_eq!(g.step(6.0, 4.0), Some(4.0));
        let f = g.toggle_adaptive();
        assert_eq!(f.id(), "16");
        let f = f.wider();
        assert_eq!(f.toggle_adaptive().id(), "auto", "back to the level it had");
        assert_eq!(f.toggle_adaptive().toggle_adaptive().id(), "8", "and to the fixed grid it had");
        assert!(Grid { on: false, ..g }.toggle_adaptive().on);
    }

    #[test]
    fn ids_labels_and_json_round_trip() {
        for (id, _) in Grid::options() {
            let g = Grid::default().with_id(&id).unwrap();
            assert_eq!(g.id(), id);
            assert_eq!(Grid::from_json(&g.to_json()), g);
        }
        assert_eq!(Grid::default().with_id("16t").unwrap().label(), "1/16T");
        assert_eq!(Grid::default().with_id("7"), None);
        assert_eq!(Grid::from_json(&serde_json::json!({ "grid": "nonsense", "on": false })), Grid { on: false, ..Grid::default() });
    }

    #[test]
    fn nudge_by_grid_note_or_time() {
        assert_eq!(Nudge::Grid.beats(0.25, 120.0), 0.25);
        assert_eq!(Nudge::Note(32).beats(1.0, 120.0), 0.125);
        assert!((Nudge::Ms(100).beats(1.0, 120.0) - 0.2).abs() < 1e-12); // 0.1 s at 2 beats a second
        assert_eq!(Nudge::from_id("10ms"), Some(Nudge::Ms(10)));
        assert_eq!(Nudge::from_id("64").unwrap().label(), "1/64");
        assert_eq!(Nudge::from_id("x"), None);
        assert!(Nudge::Grid.on_grid() && !Nudge::Ms(1).on_grid());
    }
}
