//! The toolbar's Snap, grid and Nudge (web Toolbar.tsx SNAP and NUDGE lists, main.tsx `snapTicks`, `nudgeTicks`,
//! `stepSnap`, `toggleTriplet`, `toggleSnap`): which grid edits snap to, whether Snap is on, and how far the arrows
//! nudge. Beats everywhere (quarter notes). `Auto` is the grid that follows the zoom (`edit::grid_step`), the
//! native editor's way before the toolbar had a choice.
use crate::edit::grid_step;

/// A tick, the finest place a free edit lands on (project::PPQ is 960).
const FINEST: f64 = 1.0 / 960.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Div {
    /// The grid that follows the zoom.
    Auto,
    Bar,
    /// 1/n of a whole note: 2, 4, 8, 16 or 32.
    N(u32),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Grid {
    pub div: Div,
    /// Three in the time of two (not for Auto and Bar).
    pub triplet: bool,
    pub on: bool,
}

/// 1/16 to start, as the old app's toolbar (main.tsx `snap: "16"`).
impl Default for Grid { fn default() -> Self { Grid { div: Div::N(16), triplet: false, on: true } } }

/// The fixed divisions, wide to narrow.
pub const DIVS: [u32; 5] = [2, 4, 8, 16, 32];

impl Grid {
    /// The grid in beats at this zoom; None while Snap is off.
    pub fn step(&self, ppb: f64, beats_per_bar: f64) -> Option<f64> {
        if !self.on { return None; }
        Some(match self.div {
            Div::Auto => grid_step(ppb),
            Div::Bar => beats_per_bar,
            Div::N(n) => 4.0 / n as f64 * if self.triplet { 2.0 / 3.0 } else { 1.0 },
        })
    }
    /// What edits snap with: the grid, or a tick when Snap is off (so `edit::snap` leaves a place as it is).
    pub fn snap_step(&self, ppb: f64, beats_per_bar: f64) -> f64 { self.step(ppb, beats_per_bar).unwrap_or(FINEST) }
    /// Option+2 (wider) and Option+1 (narrower): one division along the list; Auto and Bar start from 1/16 and 1/4.
    pub fn narrower(mut self) -> Grid { self.shift(1) }
    pub fn wider(mut self) -> Grid { self.shift(-1) }
    fn shift(&mut self, d: i32) -> Grid {
        self.on = true;
        let at = match self.div { Div::N(n) => DIVS.iter().position(|x| *x == n).unwrap_or(3) as i32, Div::Auto => 3, Div::Bar => 0 };
        let to = match self.div {
            Div::Bar if d < 0 => return *self,
            Div::Bar => 1, // 1/4 is the first the narrower grid reaches from the bar
            _ => at + d,
        };
        if to < 0 { self.div = Div::Bar; } else { self.div = Div::N(DIVS[(to as usize).min(DIVS.len() - 1)]); }
        *self
    }
    /// Option+3: triplets on and off (Auto and Bar become 1/16 and 1/2 first, as the web does).
    pub fn toggle_triplet(mut self) -> Grid {
        self.on = true;
        self.div = match self.div { Div::Auto => Div::N(16), Div::Bar => Div::N(2), d => d };
        self.triplet = !self.triplet;
        self
    }
    /// Option+4.
    pub fn toggle_snap(mut self) -> Grid { self.on = !self.on; self }
    /// The pop-up's id: "auto", "bar", "16", "8t" (Snap on or off is its own switch).
    pub fn id(&self) -> String {
        match self.div { Div::Auto => "auto".into(), Div::Bar => "bar".into(), Div::N(n) => format!("{n}{}", if self.triplet { "t" } else { "" }) }
    }
    pub fn with_id(mut self, id: &str) -> Option<Grid> {
        let (div, tr) = match id {
            "auto" => (Div::Auto, false),
            "bar" => (Div::Bar, false),
            s => { let (n, t) = s.strip_suffix('t').map_or((s, false), |n| (n, true)); let n: u32 = n.parse().ok()?; if !DIVS.contains(&n) { return None; } (Div::N(n), t) }
        };
        self.div = div;
        self.triplet = tr;
        Some(self)
    }
    pub fn label(&self) -> String { label_of(&self.id()) }
    /// Every grid the toolbar's Snap pop-up offers, as the old app's: Bar, 1/2 to 1/32T (Auto is only an older choice
    /// read back; the pop-up's last item, Off, is the toolbar's).
    pub fn options() -> Vec<(String, String)> {
        let mut v = vec![("bar".to_string(), "Bar".to_string())];
        for n in DIVS { for t in [false, true] { let id = format!("{n}{}", if t { "t" } else { "" }); v.push((id.clone(), label_of(&id))); } }
        v
    }
    pub fn to_json(&self) -> serde_json::Value { serde_json::json!({ "grid": self.id(), "on": self.on }) }
    pub fn from_json(v: &serde_json::Value) -> Grid {
        let g = Grid::default();
        let on = v.get("on").and_then(|x| x.as_bool()).unwrap_or(true);
        let mut g = v.get("grid").and_then(|x| x.as_str()).filter(|s| *s != "auto").and_then(|s| g.with_id(s)).unwrap_or(g);
        g.on = on;
        g
    }
}

fn label_of(id: &str) -> String {
    match id {
        "auto" => "Auto".into(),
        "bar" => "Bar".into(),
        s => format!("1/{}{}", s.trim_end_matches('t'), if s.ends_with('t') { "T" } else { "" }),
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
        assert_eq!(Grid { div: Div::Auto, ..Grid::default() }.step(12.0, 4.0), Some(1.0)); // Auto follows the zoom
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
    fn narrow_and_widen_walk_the_list_and_stop_at_its_ends() {
        let g = Grid::default().with_id("16").unwrap();
        assert_eq!(g.narrower().div, Div::N(32));
        assert_eq!(g.narrower().narrower().div, Div::N(32));
        assert_eq!(g.wider().div, Div::N(8));
        let bar = Grid { div: Div::N(2), ..g }.wider();
        assert_eq!(bar.div, Div::Bar);
        assert_eq!(bar.wider().div, Div::Bar);
        assert_eq!(bar.narrower().div, Div::N(4));
        assert_eq!(Grid { div: Div::Auto, ..Grid::default() }.narrower().div, Div::N(32)); // Auto starts from 1/16
        assert!(Grid { on: false, ..g }.narrower().on, "choosing a grid turns Snap on");
    }

    #[test]
    fn the_triplet_key_flips_and_remembers_the_division() {
        let g = Grid::default().with_id("4").unwrap().toggle_triplet();
        assert_eq!(g.id(), "4t");
        assert_eq!(g.toggle_triplet().id(), "4");
        assert_eq!(Grid { div: Div::Auto, ..Grid::default() }.toggle_triplet().id(), "16t");
        assert_eq!(Grid { div: Div::Bar, ..Grid::default() }.toggle_triplet().id(), "2t");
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
