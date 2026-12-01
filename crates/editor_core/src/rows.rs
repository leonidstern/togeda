//! The arrangement's rows from top to bottom (web/src/arrange/main.tsx sceneNow `rows`): each track's row, then, when
//! its takes show, one row per take lane under it. Heights are in px; y is from the top of the first row, before the
//! view's scroll. Pure: no window. A row kind or a height of its own (automation lanes under a track, track heights)
//! goes in here, so drawing and hit tests stay one layout.
use std::ops::Range;

/// A take lane's row (theme H_CTL, sizes.ts `take`).
pub const LANE_H: f32 = 28.0;

/// What a y is over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slot {
    Track(usize),
    /// Track, take lane (its index in the track's `lanes`).
    Lane(usize, usize),
}
impl Slot {
    pub fn track(self) -> usize { match self { Slot::Track(t) | Slot::Lane(t, _) => t } }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Rows {
    track_h: f32,
    lane_h: f32,
    /// Each track's top, then the bottom of the last one's block (its lanes included): tracks + 1 values.
    tops: Vec<f32>,
    /// Take lanes shown under each track (0 when hidden or it has none).
    lanes: Vec<usize>,
}

impl Rows {
    /// `lanes`: the take lanes shown under each track, in track order.
    pub fn new(track_h: f32, lane_h: f32, lanes: impl IntoIterator<Item = usize>) -> Rows {
        let lanes: Vec<usize> = lanes.into_iter().collect();
        let mut tops = Vec::with_capacity(lanes.len() + 1);
        let mut y = 0.0;
        for &n in &lanes {
            tops.push(y);
            y += track_h + n as f32 * lane_h;
        }
        tops.push(y);
        Rows { track_h, lane_h, tops, lanes }
    }
    /// Every track one row tall, no lanes.
    pub fn uniform(tracks: usize, track_h: f32) -> Rows { Rows::new(track_h, LANE_H, std::iter::repeat_n(0, tracks)) }
    pub fn tracks(&self) -> usize { self.lanes.len() }
    pub fn track_h(&self) -> f32 { self.track_h }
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
    /// Take lane `k` of track `ti`: its top.
    pub fn lane_top(&self, ti: usize, k: usize) -> f32 { self.top(ti) + self.track_h + k as f32 * self.lane_h }
    /// Top and height of a slot.
    pub fn span(&self, s: Slot) -> (f32, f32) {
        match s { Slot::Track(t) => (self.top(t), self.track_h), Slot::Lane(t, k) => (self.lane_top(t, k), self.lane_h) }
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
        let dy = y - self.top(ti) - self.track_h;
        if dy < 0.0 { return Some(Slot::Track(ti)); }
        Some(Slot::Lane(ti, ((dy / self.lane_h).floor() as usize).min(self.lanes_of(ti).saturating_sub(1))))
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

#[cfg(test)]
mod tests {
    use super::*;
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
}
