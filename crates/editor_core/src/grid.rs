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

impl Grid {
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
