//! The arrangement's rows from top to bottom (as the deleted web editor's arrange/main.tsx sceneNow `rows` did): each track's row, then, when
//! its takes show, one row per take lane under it, then one row per automation lane shown in its own row. Heights are in px; y is from the top of the first row, before the
//! view's scroll. Pure: no window. A row kind or a height of its own (automation lanes under a track, track heights)
//! goes in here, so drawing and hit tests stay one layout.
use std::ops::Range;

/// A take lane's row (theme H_CTL, sizes.ts `take`).
pub const LANE_H: f32 = 28.0;
/// An automation lane's own row (web automation.ts AUTO_H).
pub const AUTO_H: f32 = 44.0;

/// What a y is over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slot {
    Track(usize),
    /// Track, take lane (its index in the track's `lanes`).
    Lane(usize, usize),
    /// Track, automation lane shown in its own row (its index among the track's own rows).
    Auto(usize, usize),
}
impl Slot {
    pub fn track(self) -> usize { match self { Slot::Track(t) | Slot::Lane(t, _) | Slot::Auto(t, _) => t } }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Rows {
    /// The default track height: every track at least this tall, and what rows past the last count in.
    track_h: f32,
    /// Each track's own height (a header grows to fit its inserts); missing ones are `track_h`.
    heights: Vec<f32>,
    /// Main's row (its header's height).
    main_h: f32,
    /// Automation lanes in their own rows under Main (they stay with it, pinned at the bottom).
    main_autos: usize,
    lane_h: f32,
    auto_h: f32,
    /// Each track's top, then the bottom of the last one's block (its lanes included): tracks + 1 values.
    tops: Vec<f32>,
    /// Take lanes shown under each track (0 when hidden or it has none).
    lanes: Vec<usize>,
    /// Automation lanes in their own rows under each track (after its take lanes).
    autos: Vec<usize>,
}

impl Rows {
    /// `lanes`: the take lanes shown under each track, in track order.
    pub fn new(track_h: f32, lane_h: f32, lanes: impl IntoIterator<Item = usize>) -> Rows {
        Rows::with_autos(track_h, lane_h, lanes, AUTO_H, std::iter::empty())
    }
    /// `new` with automation lanes in their own rows: `autos` is each track's count, in track order (missing: 0).
    pub fn with_autos(track_h: f32, lane_h: f32, lanes: impl IntoIterator<Item = usize>, auto_h: f32, autos: impl IntoIterator<Item = usize>) -> Rows {
        Rows::with_heights(track_h, [], lane_h, lanes, auto_h, autos)
    }
    /// `with_autos` with each track's own height (`heights`, in track order; a missing or smaller one is `track_h`).
    pub fn with_heights(track_h: f32, heights: impl IntoIterator<Item = f32>, lane_h: f32, lanes: impl IntoIterator<Item = usize>, auto_h: f32, autos: impl IntoIterator<Item = usize>) -> Rows {
        let lanes: Vec<usize> = lanes.into_iter().collect();
        let mut autos: Vec<usize> = autos.into_iter().collect();
        autos.resize(lanes.len(), 0);
        let mut heights: Vec<f32> = heights.into_iter().map(|h| h.max(track_h)).collect();
        heights.resize(lanes.len(), track_h);
        let mut tops = Vec::with_capacity(lanes.len() + 1);
        let mut y = 0.0;
        for ((&n, &a), &h) in lanes.iter().zip(&autos).zip(&heights) {
            tops.push(y);
            y += h + n as f32 * lane_h + a as f32 * auto_h;
        }
        tops.push(y);
        Rows { track_h, heights, main_h: track_h, main_autos: 0, lane_h, auto_h, tops, lanes, autos }
    }
    /// The same rows with the tracks marked in `hidden` (members of a closed group) taking no room: no row, lanes or
    /// automation rows. They keep their index, so a row number still names the same track.
    pub fn with_hidden(mut self, hidden: &[bool]) -> Rows {
        let n = self.lanes.len();
        for i in (0..n).filter(|&i| hidden.get(i).copied().unwrap_or(false)) {
            self.heights[i] = 0.0;
            self.lanes[i] = 0;
            self.autos[i] = 0;
        }
        let mut y = 0.0;
        for i in 0..self.lanes.len() {
            self.tops[i] = y;
            y += self.heights[i] + self.lanes[i] as f32 * self.lane_h + self.autos[i] as f32 * self.auto_h;
        }
        if let Some(last) = self.tops.last_mut() { *last = y; }
        self
    }
    /// Whether track `ti` takes no room (inside a closed group).
    pub fn hidden(&self, ti: usize) -> bool { self.heights.get(ti).is_some_and(|&h| h <= 0.0) }
    /// The same rows with Main's row `h` tall (never under the default track height).
    pub fn with_main(mut self, h: f32) -> Rows { self.main_h = h.max(self.track_h); self }
    /// The same rows with `n` automation lanes in their own rows under Main.
    pub fn with_main_autos(mut self, n: usize) -> Rows { self.main_autos = n; self }
    /// Every track one row tall, no lanes.
    pub fn uniform(tracks: usize, track_h: f32) -> Rows { Rows::new(track_h, LANE_H, std::iter::repeat_n(0, tracks)) }
    pub fn tracks(&self) -> usize { self.lanes.len() }
    /// The default track height.
    pub fn track_h(&self) -> f32 { self.track_h }
    /// Track `ti`'s own row height (its header grows to fit its inserts); past the last, the default.
    pub fn track_h_of(&self, ti: usize) -> f32 { self.heights.get(ti).copied().unwrap_or(self.track_h) }
    /// Main's row height.
    pub fn main_h(&self) -> f32 { self.main_h }
    /// The automation lanes shown in their own rows under Main.
    pub fn main_autos(&self) -> usize { self.main_autos }
    /// Main's whole block: its row and its own automation rows. `main_top` and the helpers after it take this height.
    pub fn main_block_h(&self) -> f32 { self.main_h + self.main_autos as f32 * self.auto_h }
    /// Own automation row `k` of Main: its top from the top of Main's row.
    pub fn main_auto_top(&self, k: usize) -> f32 { self.main_h + k as f32 * self.auto_h }
    pub fn lane_h(&self) -> f32 { self.lane_h }
    /// The take lanes shown under track `ti`.
    pub fn lanes_of(&self, ti: usize) -> usize { self.lanes.get(ti).copied().unwrap_or(0) }
    /// Track `ti`'s top (past the last track: where one more would go).
    pub fn top(&self, ti: usize) -> f32 {
        match self.tops.get(ti) {
            Some(&y) if ti < self.lanes.len() => y,
            _ => self.total() + (ti - self.lanes.len()) as f32 * self.track_h,
        }
    }
    pub fn auto_h(&self) -> f32 { self.auto_h }
    /// The automation lanes shown in their own rows under track `ti`.
    pub fn autos_of(&self, ti: usize) -> usize { self.autos.get(ti).copied().unwrap_or(0) }
    /// Own automation row `k` of track `ti`: its top (under the track's take lanes).
    pub fn auto_top(&self, ti: usize, k: usize) -> f32 { self.top(ti) + self.track_h_of(ti) + self.lanes_of(ti) as f32 * self.lane_h + k as f32 * self.auto_h }
    /// Take lane `k` of track `ti`: its top.
    pub fn lane_top(&self, ti: usize, k: usize) -> f32 { self.top(ti) + self.track_h_of(ti) + k as f32 * self.lane_h }
    /// Top and height of a slot.
    pub fn span(&self, s: Slot) -> (f32, f32) {
        match s { Slot::Track(t) => (self.top(t), self.track_h_of(t)), Slot::Lane(t, k) => (self.lane_top(t, k), self.lane_h), Slot::Auto(t, k) => (self.auto_top(t, k), self.auto_h) }
    }
    /// The height of every row.
    pub fn total(&self) -> f32 { *self.tops.last().unwrap_or(&0.0) }
    /// The track whose block (its row and lanes) holds `y`; past the last track it counts on in track rows, as the
    /// fixed layout did (a drop under the last track names the row it would land on). None above the first.
    pub fn track_at(&self, y: f32) -> Option<usize> {
        if y < 0.0 { return None; }
        let total = self.total();
        if y >= total { return Some(self.tracks() + ((y - total) / self.track_h).floor() as usize); }
        Some(self.tops.partition_point(|&t| t <= y) - 1)
    }
    /// What `y` is over: a track's row or one of its lanes (None above the first row or past the last).
    pub fn at(&self, y: f32) -> Option<Slot> {
        let ti = self.track_at(y)?;
        if ti >= self.tracks() { return None; }
        let dy = y - self.top(ti) - self.track_h_of(ti);
        if dy < 0.0 { return Some(Slot::Track(ti)); }
        let takes = self.lanes_of(ti);
        let under = dy - takes as f32 * self.lane_h;
        if under >= 0.0 && self.autos_of(ti) > 0 {
            return Some(Slot::Auto(ti, ((under / self.auto_h).floor() as usize).min(self.autos_of(ti) - 1)));
        }
        Some(Slot::Lane(ti, ((dy / self.lane_h).floor() as usize).min(takes.saturating_sub(1))))
    }
    /// The tracks whose blocks reach into `y0..y1`.
    pub fn visible(&self, y0: f32, y1: f32) -> Range<usize> {
        let n = self.tracks();
        let a = self.track_at(y0.max(0.0)).unwrap_or(0).min(n);
        let b = self.track_at(y1.max(0.0)).map_or(0, |t| t + 1).min(n);
        a..b.max(a)
    }
    /// Track rows moved by a drag of `dy` px from a press in track `from` (a clip drag's track change): the track
    /// under the pointer now, counting on in track rows above the first and past the last.
    pub fn moved(&self, from: usize, y0: f32, dy: f32) -> isize {
        let y = y0 + dy;
        let to = if y < 0.0 { (y / self.track_h).floor() as isize } else { self.track_at(y).unwrap_or(0) as isize };
        to - from as isize
    }
}

/// Main's row (web main.tsx `pinOf`): not one of `Rows`' tracks. It sits under the last track while the tracks fit and
/// stays at the bottom of the view when they don't, the tracks scrolling behind it. `total` is the tracks' height,
/// `y_px` the scroll, `avail` the arrangement's height (under the ruler), `main_h` Main's row. Returns its top in the
/// arrangement area. `main_h` is Main's whole block (`Rows::main_block_h`: its row and its own automation rows).
pub fn main_top(total: f32, y_px: f32, avail: f32, main_h: f32) -> f32 { (total - y_px).min(avail - main_h).max(0.0) }
/// Whether Main is pinned to the bottom (the tracks reach under it).
pub fn main_pinned(total: f32, y_px: f32, avail: f32, main_h: f32) -> bool { total - y_px > avail - main_h }
/// The furthest the tracks scroll: the last one ends at Main's top.
pub fn main_scroll_max(total: f32, avail: f32, main_h: f32) -> f32 { (total - (avail - main_h)).max(0.0) }
/// Whether `y` (in the arrangement area, under the ruler) is on Main's row.
pub fn over_main(y: f32, total: f32, y_px: f32, avail: f32, main_h: f32) -> bool {
    let t = main_top(total, y_px, avail, main_h);
    avail > 0.0 && y >= t && y < t + main_h
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn main_sits_under_few_tracks_and_pins_under_many() {
        // 2 tracks of 64 in a 400 px view: Main right under them.
        assert_eq!(main_top(128.0, 0.0, 400.0, 64.0), 128.0);
        assert!(!main_pinned(128.0, 0.0, 400.0, 64.0));
        assert!(over_main(130.0, 128.0, 0.0, 400.0, 64.0));
        assert!(!over_main(127.0, 128.0, 0.0, 400.0, 64.0));
        // 10 tracks: pinned at the bottom, the tracks scroll above it to their last row.
        assert_eq!(main_top(640.0, 0.0, 400.0, 64.0), 336.0);
        assert!(main_pinned(640.0, 0.0, 400.0, 64.0));
        assert_eq!(main_scroll_max(640.0, 400.0, 64.0), 304.0);
        assert_eq!(main_top(640.0, 304.0, 400.0, 64.0), 336.0);
        assert!(!main_pinned(640.0, 304.0, 400.0, 64.0), "at the end the last track ends where Main starts");
        assert_eq!(main_scroll_max(128.0, 400.0, 64.0), 0.0);
        assert!(!over_main(10.0, 128.0, 0.0, 0.0, 64.0), "nothing before the first paint");
    }
    #[test]
    fn a_closed_groups_members_take_no_room_and_keep_their_index() {
        let r = Rows::new(64.0, 22.0, [0, 2, 0, 0]).with_hidden(&[false, true, true, false]);
        assert_eq!((r.top(0), r.top(1), r.top(2), r.top(3), r.total()), (0.0, 64.0, 64.0, 64.0, 128.0));
        assert!(r.hidden(1) && r.hidden(2) && !r.hidden(3));
        assert_eq!(r.lanes_of(1), 0, "a hidden track's take lanes go too");
        assert_eq!(r.at(70.0), Some(Slot::Track(3)), "the row under the group is the next shown one");
    }
    #[test]
    fn main_takes_its_own_automation_rows_with_it() {
        let r = Rows::uniform(10, 64.0).with_main(64.0).with_main_autos(2);
        assert_eq!((r.main_h(), r.main_autos(), r.main_block_h()), (64.0, 2, 152.0));
        assert_eq!((r.main_auto_top(0), r.main_auto_top(1)), (64.0, 108.0));
        // 10 tracks in 400 px: the block is pinned at the bottom, its rows under Main's own.
        let (total, avail, blk) = (r.total(), 400.0, r.main_block_h());
        assert_eq!(main_top(total, 0.0, avail, blk), 248.0);
        assert!(main_pinned(total, 0.0, avail, blk));
        assert_eq!(main_scroll_max(total, avail, blk), 640.0 - 248.0);
        assert!(over_main(399.0, total, 0.0, avail, blk), "an own row is on Main's block");
        assert!(!over_main(247.0, total, 0.0, avail, blk));
        // few tracks: right under the last one, the block's rows after it
        let few = Rows::uniform(2, 64.0).with_main_autos(1);
        assert_eq!(main_top(few.total(), 0.0, 400.0, few.main_block_h()), 128.0);
        assert_eq!(Rows::uniform(2, 64.0).main_block_h(), 64.0);
    }
    #[test]
    fn uniform_rows_are_the_old_fixed_layout() {
        let r = Rows::uniform(3, 64.0);
        assert_eq!(r.top(2), 128.0);
        assert_eq!(r.total(), 192.0);
        assert_eq!(r.at(130.0), Some(Slot::Track(2)));
        assert_eq!(r.at(200.0), None);
        assert_eq!(r.track_at(200.0), Some(3), "under the last track the rows count on");
        assert_eq!(r.track_at(-1.0), None);
        assert_eq!(r.visible(10.0, 70.0), 0..2);
    }
    #[test]
    fn own_automation_rows_sit_under_the_takes() {
        // track 0: one take lane and two automation rows; track 1: nothing; track 2: one automation row
        let r = Rows::with_autos(64.0, 28.0, [1, 0, 0], 44.0, [2, 0, 1]);
        assert_eq!(r.top(1), 64.0 + 28.0 + 88.0);
        assert_eq!(r.auto_top(0, 0), 92.0);
        assert_eq!(r.auto_top(0, 1), 136.0);
        assert_eq!(r.at(80.0), Some(Slot::Lane(0, 0)));
        assert_eq!(r.at(92.0), Some(Slot::Auto(0, 0)));
        assert_eq!(r.at(179.0), Some(Slot::Auto(0, 1)));
        assert_eq!(r.at(180.0), Some(Slot::Track(1)));
        assert_eq!(r.span(Slot::Auto(2, 0)), (r.top(2) + 64.0, 44.0));
        assert_eq!(r.total(), 180.0 + 64.0 + 64.0 + 44.0);
        assert_eq!(r.at(r.top(2) + 70.0), Some(Slot::Auto(2, 0)));
        assert_eq!(r.track_at(150.0), Some(0), "an own row belongs to its track");
        assert_eq!(r.visible(100.0, 190.0), 0..2);
        // no autos: the same layout as before
        assert_eq!(Rows::with_autos(64.0, 28.0, [1], 44.0, []), Rows::new(64.0, 28.0, [1]));
    }
    #[test]
    fn take_lanes_sit_under_their_track() {
        // track 0 shows 2 lanes, track 1 none, track 2 one
        let r = Rows::new(64.0, 28.0, [2, 0, 1]);
        assert_eq!(r.top(1), 120.0);
        assert_eq!(r.lane_top(0, 1), 92.0);
        assert_eq!(r.at(63.0), Some(Slot::Track(0)));
        assert_eq!(r.at(64.0), Some(Slot::Lane(0, 0)));
        assert_eq!(r.at(119.0), Some(Slot::Lane(0, 1)));
        assert_eq!(r.at(120.0), Some(Slot::Track(1)));
        assert_eq!(r.at(185.0), Some(Slot::Track(2)));
        assert_eq!(r.at(250.0), Some(Slot::Lane(2, 0)));
        assert_eq!(r.total(), 276.0);
        assert_eq!(r.span(Slot::Lane(2, 0)), (248.0, 28.0));
        assert_eq!(r.visible(100.0, 130.0), 0..2);
        assert_eq!(r.moved(0, 10.0, 115.0), 1);
        assert_eq!(r.moved(1, 130.0, -140.0), -2);
    }
    #[test]
    fn tracks_grow_with_their_own_heights() {
        // heights 64, 100 (one take lane under it), 64 (one own automation row), 82 (its own row only)
        let r = Rows::with_heights(64.0, [64.0, 100.0, 40.0, 82.0], 28.0, [0, 1, 0, 0], 44.0, [0, 0, 1, 0]).with_main(90.0);
        assert_eq!(r.track_h_of(2), 64.0, "never under the default");
        assert_eq!((r.top(0), r.top(1), r.top(2), r.top(3)), (0.0, 64.0, 192.0, 300.0));
        assert_eq!(r.total(), 382.0);
        assert_eq!(r.main_h(), 90.0);
        assert_eq!(r.span(Slot::Track(1)), (64.0, 100.0));
        assert_eq!(r.lane_top(1, 0), 164.0);
        assert_eq!(r.auto_top(2, 0), 256.0);
        assert_eq!(r.at(63.0), Some(Slot::Track(0)));
        assert_eq!(r.at(163.0), Some(Slot::Track(1)), "a tall header's row runs to its own height");
        assert_eq!(r.at(164.0), Some(Slot::Lane(1, 0)));
        assert_eq!(r.at(256.0), Some(Slot::Auto(2, 0)));
        assert_eq!(r.at(299.0), Some(Slot::Auto(2, 0)));
        assert_eq!(r.at(300.0), Some(Slot::Track(3)));
        assert_eq!(r.at(381.0), Some(Slot::Track(3)));
        assert_eq!(r.at(382.0), None);
        assert_eq!(r.track_at(250.0), Some(2));
        assert_eq!(r.track_at(382.0 + 64.0), Some(5), "past the last the default rows count on");
        assert_eq!(r.top(5), 382.0 + 64.0);
        assert_eq!(r.visible(70.0, 200.0), 1..3);
        assert_eq!(r.visible(0.0, 63.0), 0..1);
        assert_eq!(r.visible(299.0, 300.0), 2..4);
        // a clip drag from track 0 down into track 3 and back up
        assert_eq!(r.moved(0, 10.0, 300.0), 3);
        assert_eq!(r.moved(3, 310.0, -250.0), -3);
        assert_eq!(r.moved(1, 70.0, -100.0), -2, "above the first row it counts in default rows");
    }
    #[test]
    fn no_heights_is_the_uniform_layout() {
        assert_eq!(Rows::with_heights(64.0, [], 28.0, [1, 0], 44.0, [0, 1]), Rows::with_autos(64.0, 28.0, [1, 0], 44.0, [0, 1]));
        assert_eq!(Rows::uniform(2, 64.0).main_h(), 64.0);
    }
}
