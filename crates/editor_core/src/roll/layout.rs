//! Where everything in the piano roll sits (web arrange/ui/PianoRoll.tsx: RULER 24, KEYS 44, a bar over the lane, rows
//! 6-24 px). Pure functions of a `Geom`: pixel and tick maps, the rows (with Fold), what a point hits. No window in
//! here, so every rule is tested. Ticks are the timeline's (960 a beat); a note's own tick is the clip's source tick, so
//! a note sits at `n.t + shift` on the timeline (`shift` = the clip's start minus where its source begins).
use project::types::Note;

/// The arrangement's one-row ruler (Leo 2026-12-04, roll pick 1: 18 pt, was 24).
pub const RULER: f32 = 18.0;
pub const KEYS: f32 = 44.0;
/// The keys column on a drum track, wide enough for pad names (pick 7).
pub const PAD_KEYS: f32 = 76.0;
/// The lanes' bar on the roll's bottom edge (their tabs and readout; Leo 2026-12-04, roll pick 4: at the foot, so it
/// never moves when the lanes are sized).
pub const LANE_BAR: f32 = 20.0;
/// Px over the line between the notes and the lanes that size the lanes (drag up: taller): `hit::REACH` either side
/// (Leo 2026-12-04, hit size), but a note there keeps its press (`region_over`); within `LANE_EDGE_CORE` the line wins.
pub const LANE_EDGE: f32 = crate::hit::REACH;
pub const LANE_EDGE_CORE: f32 = 3.0;
/// Under this height the roll is short (pick 8): the lanes close to their bar, the notes take the room.
pub const SHORT: f32 = 220.0;
/// Px of a note's ends that change its length or start: `hit::REACH` either side of the end (outside the note, the
/// nearest note's end; inside, at most a third of it), from `NARROW` px wide.
pub const EDGE: f32 = crate::hit::REACH;
pub const NARROW: f32 = 15.0;
pub const ROW_MIN: f32 = 6.0;
/// Rows twice the old 10 px to start, up to 48 (Leo 2026-12-03, "notes also mega small need bigger maybe 2x").
pub const ROW_MAX: f32 = 48.0;
/// 18 to start: a note (the row less 2) is 16 pt, as tall as the Loop button (Leo 2026-12-04, "this size for midi note pls").
pub const ROW_DEFAULT: f32 = 18.0;
pub const LANE_MIN: f32 = 30.0;
pub const LANE_DEFAULT: f32 = 52.0;
/// Rows a white key's name shows from (every white key named from this row height; below it only the Cs).
pub const NAME_ROW: f32 = 14.0;
/// The size a note's name is drawn at: the largest of `sizes` (largest first) whose capitals fit the note (a row less a
/// pixel above and below) with a pixel above and below them and whose name fits its width; none where nothing fits (Leo
/// 2026-12-03: "notes now full pill size font", then "i dont see notes": names at every default row, small and inset).
pub fn note_name_size(row: f32, w: f32, sizes: &[f32]) -> Option<f32> {
    sizes.iter().copied().find(|&s| CAP * s + 2.0 <= row - 2.0 && w >= 3.0 * s + 6.0)
}
/// Overlapping notes on one row (Leo 2026-12-04, a C3 row of short overlapping notes piled their names and darkened
/// where they overlapped): each stretch of the row belongs to the latest-starting note over it, so nothing draws twice
/// and a note's name has only its own part. `spans` are (start, end) on one row; out come (index, from, to), in order,
/// never overlapping, covering what the spans cover.
pub fn row_owners(spans: &[(f64, f64)]) -> Vec<(usize, f64, f64)> {
    let mut cuts: Vec<f64> = spans.iter().flat_map(|&(a, b)| [a, b]).collect();
    cuts.sort_by(f64::total_cmp);
    cuts.dedup();
    let mut out: Vec<(usize, f64, f64)> = Vec::new();
    for w in cuts.windows(2) {
        let (a, b) = (w[0], w[1]);
        let owner = spans.iter().enumerate().filter(|(_, s)| s.0 <= a && s.1 >= b && s.1 > s.0)
            .max_by(|x, y| x.1.0.total_cmp(&y.1.0).then(x.0.cmp(&y.0))).map(|(i, _)| i);
        let Some(i) = owner else { continue };
        match out.last_mut() { Some(l) if l.0 == i && l.2 == a => l.2 = b, _ => out.push((i, a, b)) }
    }
    out
}
/// Inter's capital height as a share of its size.
const CAP: f32 = 0.727;
/// Nearest stem a click in the lane takes, px (`hit::REACH`).
pub const STEM_NEAR: f32 = crate::hit::REACH;

const NAMES: [&str; 12] = ["C", "C♯", "D", "D♯", "E", "F", "F♯", "G", "G♯", "A", "A♯", "B"];
/// C3 is middle C (60), as in Live and Logic.
pub fn note_name(p: i64) -> String { format!("{}{}", NAMES[p.rem_euclid(12) as usize], p.div_euclid(12) - 2) }
pub fn is_black(p: i64) -> bool { matches!(p.rem_euclid(12), 1 | 3 | 6 | 8 | 10) }

/// Which rows the roll shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Fold { #[default] All, Notes, Scale }

pub use project::music::{scale_steps, ROOTS as SCALE_ROOTS};
/// The modes the Scale picker offers, with their names (`project::music::SCALES`).
pub const SCALE_MODES: [(&str, &str); 12] = {
    let mut m = [("", ""); 12];
    let mut i = 0;
    while i < 12 { m[i] = (project::music::SCALES[i].0, project::music::SCALES[i].1); i += 1; }
    m
};
/// "A Minor": a scale as the Scale picker and the roll's info say it.
pub fn scale_name(s: &Scale) -> String { project::music::scale_name(s.0, &s.1) }
/// A project's scale: root pitch class and mode.
pub type Scale = (i64, String);
pub fn in_scale(s: Option<&Scale>, p: i64) -> bool { project::music::in_scale(s.map(|(r, m)| (*r, m.as_str())), p) }
/// The nearest pitch in the scale (down on a tie).
pub fn snap_to_scale(s: Option<&Scale>, p: i64) -> i64 { project::music::snap_to_scale(s.map(|(r, m)| (*r, m.as_str())), p) }

/// The rows, top to bottom: every pitch, the pitches the clip has notes on, or the scale's.
pub fn rows_list(fold: Fold, notes: &[Note], scale: Option<&Scale>) -> Vec<u8> {
    let all = || (0..=127u8).rev().collect::<Vec<_>>();
    match fold {
        Fold::Notes if !notes.is_empty() => {
            let mut v: Vec<u8> = notes.iter().map(|n| n.p.clamp(0, 127) as u8).collect();
            v.sort_unstable_by(|a, b| b.cmp(a));
            v.dedup();
            v
        }
        Fold::Scale if scale.is_some_and(|s| scale_steps(&s.1).is_some()) => (0..=127u8).rev().filter(|p| in_scale(scale, *p as i64)).collect(),
        _ => all(),
    }
}

/// A drum clip's rows (pick 7): the kit's pads and every pitch a note is on, top to bottom by key; the pads' names
/// are what the keys say.
pub fn pad_rows(pads: &std::collections::BTreeMap<i64, String>, notes: &[Note]) -> Vec<u8> {
    let mut v: Vec<u8> = pads.keys().map(|p| (*p).clamp(0, 127) as u8).chain(notes.iter().map(|n| n.p.clamp(0, 127) as u8)).collect();
    v.sort_unstable_by(|a, b| b.cmp(a));
    v.dedup();
    v
}

/// The roll's geometry for one frame.
#[derive(Clone, Debug, Default)]
pub struct Geom {
    pub w: f32,
    pub h: f32,
    pub row: f32,
    /// Timeline tick at the grid's left edge, and px per tick.
    pub v0: f64,
    pub ppt: f64,
    /// Pitches top to bottom, and the index of the first one in view.
    pub list: Vec<u8>,
    pub top: usize,
    /// Each lane's height, and how many lanes there are under the grid (0 to 2), 1 px apart.
    pub lane_h: f32,
    pub lanes: usize,
    /// Timeline tick of source tick 0.
    pub shift: f64,
    /// The keys column's width: KEYS, or PAD_KEYS on a drum track (pick 7); 0 reads as KEYS.
    pub keys: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Region { Ruler, Keys, Grid, LaneEdge, LaneBar, Lane(usize), LaneName(usize), Corner, Out }

/// Which part of a note a point is on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part { Move, Len, Start }

impl Geom {
    /// The keys column's width.
    pub fn kw(&self) -> f32 { if self.keys > 0.0 { self.keys } else { KEYS } }
    /// The lanes' height together.
    pub fn lanes_h(&self) -> f32 { if self.lanes == 0 { 0.0 } else { self.lanes as f32 * (self.lane_h + 1.0) } }
    pub fn grid_bottom(&self) -> f32 { self.h - self.lanes_h() - LANE_BAR }
    pub fn grid_w(&self) -> f32 { (self.w - self.kw()).max(1.0) }
    /// Rows that fit.
    pub fn rows(&self) -> usize { (((self.grid_bottom() - RULER) / self.row).floor() as usize).max(1) }
    pub fn x(&self, tick: f64) -> f32 { self.kw() + ((tick - self.v0) * self.ppt) as f32 }
    pub fn tick(&self, x: f32) -> f64 { self.v0 + (x - self.kw()) as f64 / self.ppt }
    /// Top of a pitch's row (None: folded away).
    pub fn y(&self, p: i64) -> Option<f32> {
        let i = self.list.iter().position(|q| *q as i64 == p)?;
        Some(RULER + (i as f32 - self.top as f32) * self.row)
    }
    /// The pitch of the row at `y` (clamped to the rows there are).
    pub fn pitch_at(&self, y: f32) -> i64 {
        let i = (self.top as i64 + ((y - RULER) / self.row).floor() as i64).clamp(0, self.list.len() as i64 - 1);
        self.list[i as usize] as i64
    }
    /// Index of a pitch in the rows, else of the nearest one.
    pub fn index_of(&self, p: i64) -> usize {
        self.list.iter().position(|q| *q as i64 == p).unwrap_or_else(|| self.list.iter().enumerate().min_by_key(|(_, q)| (**q as i64 - p).abs()).map_or(0, |(i, _)| i))
    }
    pub fn max_top(&self) -> usize { self.list.len().saturating_sub(self.rows()) }
    /// Top of lane `i` (the lanes sit between the notes and the bar).
    pub fn lane_y(&self, i: usize) -> f32 { self.grid_bottom() + 1.0 + i as f32 * (self.lane_h + 1.0) }
    /// Top of the lanes' bar: always the roll's foot.
    pub fn bar_y(&self) -> f32 { self.h - LANE_BAR }
    pub fn region(&self, x: f32, y: f32) -> Region {
        if x < 0.0 || y < 0.0 || x >= self.w || y >= self.h { return Region::Out; }
        if y < RULER { return if x < self.kw() { Region::Corner } else { Region::Ruler }; }
        if y >= self.bar_y() { return Region::LaneBar; }
        if self.lanes > 0 && (y - self.grid_bottom()).abs() <= LANE_EDGE { return Region::LaneEdge; }
        if y < self.grid_bottom() { return if x < self.kw() { Region::Keys } else { Region::Grid }; }
        let i = ((y - self.lane_y(0)) / (self.lane_h + 1.0)).floor() as usize;
        if self.lanes == 0 || i >= self.lanes || y < self.lane_y(0) || y >= self.lane_y(i) + self.lane_h { return Region::Out; }
        if x >= self.kw() { Region::Lane(i) } else { Region::LaneName(i) }
    }
    /// The region at (x, y), with a note keeping its press where the lanes' edge reaches over the grid (hit size: a
    /// zone never takes a neighbor's).
    pub fn region_over(&self, notes: &[Note], x: f32, y: f32) -> Region {
        let r = self.region(x, y);
        if r == Region::LaneEdge && y < self.grid_bottom() - LANE_EDGE_CORE && self.hit_note(notes, x, y).is_some() { return Region::Grid; }
        r
    }
    /// The note under a point and which part of it (its ends change length and start, from `NARROW` px wide). Later notes
    /// on top. Outside every note, the nearest note end in its row within `EDGE` (hit size, Leo 2026-12-04).
    pub fn hit_note(&self, notes: &[Note], x: f32, y: f32) -> Option<(usize, Part)> {
        if !(x >= self.kw() && x < self.w && y >= RULER && y < self.grid_bottom()) { return None; }
        let mut outside: Option<(usize, Part, f32)> = None;
        for (i, n) in notes.iter().enumerate().rev() {
            let Some(ny) = self.y(n.p) else { continue };
            let (x0, x1) = (self.x(n.t + self.shift), self.x(n.t + n.d + self.shift));
            if y < ny || y >= ny + self.row { continue; }
            if x < x0 - 1.0 || x > x1 + 1.0 {
                let (d, part) = if x < x0 { (x0 - x, Part::Start) } else { (x - x1, Part::Len) };
                if d <= EDGE && outside.as_ref().is_none_or(|o| d < o.2) { outside = Some((i, part, d)); }
                continue;
            }
            let wide = x1 - x0 > NARROW;
            let e = crate::hit::reach_in(x1 - x0);
            let part = if wide && x > x1 - e { Part::Len } else if wide && x < x0 + e { Part::Start } else { Part::Move };
            return Some((i, part));
        }
        outside.map(|(i, part, _)| (i, part))
    }
    /// The note whose stem is nearest `x` in the lane, within `STEM_NEAR` px.
    pub fn stem_at(&self, notes: &[Note], x: f32) -> Option<usize> {
        let mut best = None;
        let mut d = STEM_NEAR;
        for (i, n) in notes.iter().enumerate() {
            let k = (self.x(n.t + self.shift) - x).abs();
            if k < d { d = k; best = Some(i); }
        }
        best
    }
    /// A value 0..1 at `y` in lane `i`, and the y of a value.
    pub fn lane_value(&self, i: usize, y: f32) -> f64 { (((self.lane_y(i) + self.lane_h - 4.0 - y) / (self.lane_h - 10.0).max(1.0)) as f64).clamp(0.0, 1.0) }
    pub fn lane_at(&self, i: usize, v: f64) -> f32 { self.lane_y(i) + self.lane_h - 4.0 - (self.lane_h - 10.0) * v as f32 }
}

/// A row height kept inside 6-24 px.
pub fn clamp_row(r: f32) -> f32 { r.round().clamp(ROW_MIN, ROW_MAX) }
/// A lane height with `n` lanes: 30 px or more, at most what the roll leaves each (the grid keeps eight rows). The kept
/// height is what the person asked for; a second lane or a shorter view shows less of it.
/// The lanes' bar's top in a roll `h` px tall, with `n` lanes of `pref` px asked for (the canvas's own sums: the
/// lanes as clamped, a px between them, the bar over them).
pub fn bar_top(h: f32, _pref: f32, _row: f32, _n: usize) -> f32 { h - LANE_BAR }
/// How many lanes a roll `h` px tall shows of the `n` picked: none while it is short (pick 8, the bar stays).
pub fn lanes_shown(h: f32, n: usize) -> usize { if h < SHORT { 0 } else { n } }

pub fn clamp_lane(l: f32, h: f32, row: f32, n: usize) -> f32 {
    let n = n.max(1) as f32;
    let free = h - RULER - LANE_BAR - n;
    // The notes keep 8 rows, or half the room of a short roll: a short Detail View shrinks the lanes under LANE_MIN
    // rather than leave no notes to see.
    let keep = (8.0 * row).min(free / 2.0);
    l.max(LANE_MIN).min(((free - keep) / n).floor().max(0.0))
}

#[cfg(test)]
mod pad_tests {
    #[test]
    fn a_drum_clip_shows_its_pads_and_the_pitches_its_notes_are_on_highest_first() {
        let pads = std::collections::BTreeMap::from([(36, "Kick".to_string()), (38, "Snare".to_string())]);
        let n = |p: i64| project::types::Note { id: p.to_string(), p, t: 0.0, d: 1.0, v: 100, lk: false, c: None, r: None, off: false, op: None };
        assert_eq!(super::pad_rows(&pads, &[n(42), n(36)]), vec![42, 38, 36]);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_note_name_shows_at_the_default_row_and_never_fills_its_note() {
        use super::note_name_size;
        let sizes = [10.0, 7.0];
        assert_eq!(note_name_size(super::ROW_DEFAULT, 80.0, &sizes), Some(10.0), "the default row's notes show their name");
        assert_eq!(note_name_size(14.0, 80.0, &sizes), Some(10.0));
        assert_eq!(note_name_size(super::ROW_MIN, 80.0, &sizes), None, "too short for any name");
        assert_eq!(note_name_size(24.0, 20.0, &sizes), None, "too narrow");
        for row in [8.0, 10.0, 12.0, 14.0, 24.0] {
            if let Some(s) = note_name_size(row, 80.0, &sizes) { assert!(0.727 * s + 2.0 <= row - 2.0, "{row}: room round it"); }
        }
    }

    use super::*;

    fn note(id: &str, p: i64, t: f64, d: f64) -> Note { Note { id: id.into(), p, t, d, v: 100, lk: false, c: None, r: None, off: false, op: None } }
    fn geom() -> Geom { Geom { w: 444.0, h: 300.0, row: 10.0, v0: 0.0, ppt: 0.1, list: (0..=127u8).rev().collect(), top: 127 - 72, lane_h: 52.0, lanes: 1, shift: 0.0, keys: 0.0 } }

    /// Hit size (Leo 2026-12-04): a note's ends take presses 7 px off either side, the stems and the lanes' edge too, and
    /// a note keeps its press where the edge reaches over it.
    #[test]
    fn note_ends_stems_and_the_lane_edge_take_presses_seven_px_off() {
        let g = geom();
        let p = g.list[g.top + 2] as i64; // a row on screen
        let n = [note("a", p, 1000.0, 1000.0)];
        let (x0, x1, y) = (g.x(1000.0), g.x(2000.0), g.y(p).unwrap() + 2.0);
        assert_eq!(g.hit_note(&n, x1 + 7.0, y), Some((0, Part::Len)), "7 px past the end");
        assert_eq!(g.hit_note(&n, x1 - 7.0, y), Some((0, Part::Len)), "7 px inside the end");
        assert_eq!(g.hit_note(&n, x0 - 7.0, y), Some((0, Part::Start)), "7 px before the start");
        assert_eq!(g.hit_note(&n, x0 - 9.0, y), None, "past the reach");
        assert_eq!(g.stem_at(&n, x0 + 7.0), Some(0), "7 px off the stem");
        let gb = g.grid_bottom();
        assert_eq!(g.region(100.0, gb + 7.0), Region::LaneEdge, "7 px under the lanes' edge");
        assert_eq!(g.region(100.0, gb - 7.0), Region::LaneEdge, "7 px over it");
        let mid = gb - 6.0;
        let low = g.pitch_at(mid); // the row over the edge
        assert_eq!(g.region(100.0, mid), Region::LaneEdge);
        let over = [note("b", low, 0.0, 100_000.0)];
        assert_eq!(g.region_over(&over, 100.0, mid), Region::Grid, "a note there keeps its press");
    }

    #[test]
    fn names_follow_live_c3_is_60() {
        assert_eq!(note_name(60), "C3");
        assert_eq!(note_name(61), "C♯3");
        assert_eq!(note_name(0), "C-2");
        assert_eq!(note_name(127), "G8");
        assert!(is_black(61) && !is_black(60));
    }

    #[test]
    fn pixel_maps_round_trip() {
        let g = geom();
        assert_eq!(g.x(0.0), KEYS);
        assert_eq!(g.x(960.0), KEYS + 96.0);
        assert!((g.tick(g.x(1234.0)) - 1234.0).abs() < 1e-3);
        // Row 0 of the view is pitch 72, drawn right under the ruler.
        assert_eq!(g.y(72), Some(RULER));
        assert_eq!(g.y(71), Some(RULER + 10.0));
        assert_eq!(g.pitch_at(RULER + 5.0), 72);
        assert_eq!(g.pitch_at(RULER + 25.0), 70);
        assert_eq!(g.pitch_at(RULER - 5.0), 73, "scrolled rows above are still rows");
        assert_eq!(g.pitch_at(-5000.0), 127, "clamped to the rows there are");
        assert_eq!(g.grid_bottom(), 300.0 - 53.0 - LANE_BAR);
        assert_eq!(g.rows(), ((227.0 - RULER) / 10.0) as usize);
    }

    #[test]
    fn regions() {
        let g = geom();
        assert_eq!(g.region(10.0, 5.0), Region::Corner);
        assert_eq!(g.region(100.0, 5.0), Region::Ruler);
        assert_eq!(g.region(10.0, 100.0), Region::Keys);
        assert_eq!(g.region(100.0, 100.0), Region::Grid);
        assert_eq!(g.region(100.0, g.grid_bottom()), Region::LaneEdge, "the line over the lanes sizes them");
        assert_eq!(g.region(100.0, g.lane_y(0) + 8.0), Region::Lane(0));
        assert_eq!(g.region(10.0, g.lane_y(0) + 8.0), Region::LaneName(0), "under the keys: the lane's name");
        assert_eq!(g.region(100.0, g.h - 3.0), Region::LaneBar, "the bar is the roll's foot");
        assert_eq!(g.region(500.0, 10.0), Region::Out);
        let mut none = geom();
        none.lanes = 0;
        assert_eq!(none.grid_bottom(), none.bar_y(), "no lanes: the notes reach the bar");
        assert_eq!(none.region(100.0, none.bar_y() - 2.0), Region::Grid, "no edge to size without lanes");
        assert_eq!(none.region(100.0, none.bar_y() + 2.0), Region::LaneBar);
    }

    #[test]
    fn notes_are_hit_by_part_and_later_ones_win() {
        let g = geom();
        // 960 ticks long is 96 px; pitch 72 is the first row.
        let ns = vec![note("a", 72, 0.0, 960.0), note("b", 72, 480.0, 960.0), note("c", 70, 0.0, 100.0)];
        let y = RULER + 5.0;
        assert_eq!(g.hit_note(&ns, KEYS + 10.0, y), Some((0, Part::Move)));
        assert_eq!(g.hit_note(&ns, KEYS + 2.0, y), Some((0, Part::Start)));
        assert_eq!(g.hit_note(&ns, KEYS + 94.0, y), Some((1, Part::Move)), "b is later, so it covers a's end");
        assert_eq!(g.hit_note(&ns, KEYS + 144.0, y), Some((1, Part::Len)));
        // a note narrower than 15 px has no edges: it only moves
        assert_eq!(g.hit_note(&ns, KEYS + 9.0, RULER + 25.0), Some((2, Part::Move)));
        assert_eq!(g.hit_note(&ns, KEYS + 300.0, y), None);
        assert_eq!(g.hit_note(&ns, 10.0, y), None, "the keys aren't the grid");
    }

    #[test]
    fn a_shifted_clip_moves_its_notes() {
        let mut g = geom();
        g.shift = 960.0;
        let ns = vec![note("a", 72, 0.0, 960.0)];
        assert_eq!(g.hit_note(&ns, KEYS + 50.0, RULER + 5.0), None);
        assert_eq!(g.hit_note(&ns, KEYS + 150.0, RULER + 5.0).map(|h| h.0), Some(0));
    }

    #[test]
    fn fold_lists() {
        let ns = vec![note("a", 60, 0.0, 1.0), note("b", 64, 0.0, 1.0), note("c", 60, 5.0, 1.0)];
        assert_eq!(rows_list(Fold::All, &ns, None).len(), 128);
        assert_eq!(rows_list(Fold::Notes, &ns, None), vec![64, 60]);
        assert_eq!(rows_list(Fold::Notes, &[], None).len(), 128, "an empty clip shows every row");
        let c_major = (0, "major".to_string());
        let l = rows_list(Fold::Scale, &ns, Some(&c_major));
        assert!(l.contains(&60) && !l.contains(&61) && l[0] == 127);
        assert_eq!(rows_list(Fold::Scale, &ns, None).len(), 128, "no scale, no fold");
    }

    #[test]
    fn every_picker_mode_has_steps_and_a_name() {
        assert!(SCALE_MODES.iter().all(|(id, _)| scale_steps(id).is_some()));
        assert_eq!(scale_name(&(9, "minor".into())), "A Minor");
        assert_eq!(scale_name(&(3, "major-pent".into())), "E♭ Major Pentatonic");
    }
    #[test]
    fn scale_snapping() {
        let a_minor = (9, "minor".to_string());
        assert!(in_scale(Some(&a_minor), 69) && in_scale(Some(&a_minor), 60) && !in_scale(Some(&a_minor), 61));
        assert_eq!(snap_to_scale(Some(&a_minor), 61), 60, "down on a tie");
        assert_eq!(snap_to_scale(Some(&a_minor), 66), 65);
        assert_eq!(snap_to_scale(None, 61), 61);
    }

    #[test]
    fn heights_stay_in_range() {
        assert_eq!(clamp_row(3.0), 6.0);
        assert_eq!(clamp_row(99.0), 48.0);
        assert_eq!(clamp_row(10.4), 10.0);
        assert_eq!(clamp_lane(10.0, 400.0, 10.0, 1), 30.0);
        assert_eq!(clamp_lane(500.0, 300.0, 10.0, 1), 300.0 - RULER - LANE_BAR - 1.0 - 80.0);
        assert_eq!(clamp_lane(500.0, 300.0, 10.0, 2), ((300.0 - RULER - LANE_BAR - 2.0 - 80.0) / 2.0f32).floor());
    }

    #[test]
    fn the_lanes_bar_is_the_rolls_foot_at_every_height_and_the_lanes_sit_on_it() {
        use super::*;
        for n in 0..=2 {
            for h in [90.0, 160.0, 200.0, 240.0, 300.0, 600.0] {
                let lane_h = clamp_lane(LANE_DEFAULT * 2.0, h, ROW_DEFAULT, n);
                let g = Geom { w: 800.0, h, row: ROW_DEFAULT, v0: 0.0, ppt: 0.1, list: vec![], top: 0, lane_h, lanes: n, shift: 0.0, keys: 0.0 };
                assert_eq!(bar_top(h, LANE_DEFAULT * 2.0, ROW_DEFAULT, n), g.bar_y(), "{n} lanes, {h} px");
                assert_eq!(g.grid_bottom() + g.lanes_h(), g.bar_y(), "{n} lanes, {h} px: the lanes end on the bar");
            }
        }
        assert!(clamp_lane(LANE_DEFAULT * 2.0, 200.0, ROW_DEFAULT, 1) < LANE_DEFAULT * 2.0, "200 px squeezes the lane");
    }

    #[test]
    fn a_short_roll_closes_its_lanes_to_the_bar() {
        use super::*;
        assert_eq!(lanes_shown(SHORT - 1.0, 2), 0);
        assert_eq!(lanes_shown(SHORT, 1), 1);
        assert_eq!(lanes_shown(600.0, 2), 2);
    }

    #[test]
    fn a_short_roll_keeps_half_its_room_for_the_notes() {
        use super::*;
        // The Detail View at its shortest: the lanes give way, the notes still show.
        let h = 90.0;
        let lane = clamp_lane(LANE_DEFAULT, h, ROW_DEFAULT, 1);
        let free = h - RULER - LANE_BAR;
        assert!(lane < LANE_MIN, "the lane shrinks under its usual least height ({lane})");
        assert!(free - lane >= free / 2.0, "the notes keep half the room ({} of {free})", free - lane);
        assert_eq!(clamp_lane(LANE_DEFAULT, RULER + LANE_BAR, ROW_DEFAULT, 1), 0.0, "no room: no lane, never below 0");
    }

    #[test]
    fn lane_values() {
        let g = geom();
        let top = g.lane_at(0, 1.0);
        let bottom = g.lane_at(0, 0.0);
        assert!(top < bottom);
        assert!((g.lane_value(0, top) - 1.0).abs() < 1e-6 && g.lane_value(0, bottom).abs() < 1e-6);
        assert_eq!(g.lane_value(0, -100.0), 1.0);
        // Two lanes: the grid gives up the second one's room, the second sits 1 px under the first.
        let mut two = geom();
        two.lanes = 2;
        assert_eq!(two.grid_bottom(), 300.0 - 106.0 - LANE_BAR);
        assert_eq!(two.lane_y(1), two.lane_y(0) + 53.0);
        assert_eq!(two.region(100.0, two.lane_y(1) + 3.0), Region::Lane(1));
        assert_eq!(two.region(100.0, two.lane_y(0) + 52.5), Region::Out, "the line between them");
        let ns = vec![note("a", 60, 0.0, 10.0), note("b", 60, 960.0, 10.0)];
        assert_eq!(g.stem_at(&ns, KEYS + 98.0), Some(1));
        assert_eq!(g.stem_at(&ns, KEYS + 50.0), None);
    }
}

#[cfg(test)]
mod row_owner_tests {
    use super::row_owners;

    #[test]
    fn overlapping_notes_on_a_row_never_draw_twice() {
        // A long note, a short one inside it, one overlapping its end, one apart.
        let spans = [(0.0, 10.0), (2.0, 4.0), (8.0, 14.0), (20.0, 22.0)];
        let o = row_owners(&spans);
        assert_eq!(o, vec![(0, 0.0, 2.0), (1, 2.0, 4.0), (0, 4.0, 8.0), (2, 8.0, 14.0), (3, 20.0, 22.0)]);
        for w in o.windows(2) { assert!(w[0].2 <= w[1].1, "{w:?} overlap"); }
        // Many short notes each starting inside the last: every one keeps a part of its own, from its start.
        let pile: Vec<(f64, f64)> = (0..12).map(|i| (i as f64, i as f64 + 3.0)).collect();
        let o = row_owners(&pile);
        for (i, s) in pile.iter().enumerate() { assert!(o.iter().any(|x| x.0 == i && x.1 == s.0), "note {i} shows from its start"); }
    }
}
