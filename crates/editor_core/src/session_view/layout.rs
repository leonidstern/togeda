//! Where everything in the Session View sits (sizes from web/src/arrange/ui/Session.tsx): tracks are columns, scenes
//! rows, the Main column keeps to the right edge with the scene names, the column heads stick to the top and the
//! mixer to the bottom. One list of rectangles, in paint order, is both what the painter draws and what a click hits,
//! so the two never disagree. Only what is in view is laid out (a 100-track set lays out ~100 items, not 3,000).

pub const COL: f32 = 124.0; // a track's column, its slots and its strip
pub const MAIN: f32 = COL; // the scenes column, as wide as a track's (Leo 2026-12-02, SC6), and Main's strip
pub const GAP: f32 = 1.0; // between columns and between rows: a 1 px grid (Leo 2026-12-02, S5c on the lab)
pub const PAD: f32 = 8.0; // the grid's left and right padding
pub const ADD_RETURN: f32 = 72.0;
pub const SLOT_H: f32 = 18.0; // a slot is a thin bar with its name (S5c)
pub const HEAD_H: f32 = 24.0; // the heads' row: 2 above, 20 tall, 2 below
pub const HEAD_BOX: f32 = 20.0; // a compact head: the name over a thin line in the track's color
pub const STOP_BOX: f32 = 26.0;
pub const STOP_H: f32 = 29.0; // the Stop row: 3 above, 26 tall
pub const GRIP_H: f32 = 5.0;
pub const MIXER_MIN: f32 = 84.0;
pub const MIXER_DEFAULT: f32 = 300.0;
/// The tall strip needs this much mixer: Input and Output, sends, peak and volume, pan, the activator and S stacked
/// (see `strip_parts`); Record Enable's row comes only with `ARM_ROW` more (Leo 2026-12-03, "do recs": the faders stay
/// at mid heights, Record Enable is in the track header too). Shorter, the strips turn compact rather than draw pan over
/// the volume box.
pub const COMPACT_BELOW: f32 = STRIP_PAD_TOP + STRIP_PAD_BOTTOM + FULL_STRIP_H - ARM_ROW;
pub const STRIP_PAD_TOP: f32 = 3.0;
pub const STRIP_PAD_BOTTOM: f32 = 12.0; // room for the scrollbar above the Detail View's edge
/// The columns' scrollbar: 4 px, square (Leo's UI rules), in the strips' bottom padding, clear of the 6 points the
/// Detail View's top edge takes for its drag (shell.rs `detail_edge`).
pub const SCROLLBAR_H: f32 = 4.0;
pub const SCROLLBAR_ABOVE_EDGE: f32 = 7.0;
pub const THUMB_MIN: f32 = 24.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct R { pub x: f32, pub y: f32, pub w: f32, pub h: f32 }
impl R {
    pub fn new(x: f32, y: f32, w: f32, h: f32) -> R { R { x, y, w, h } }
    pub fn contains(&self, x: f32, y: f32) -> bool { x >= self.x && x < self.x + self.w && y >= self.y && y < self.y + self.h }
    pub fn inset(&self, l: f32, t: f32, r: f32, b: f32) -> R { R::new(self.x + l, self.y + t, (self.w - l - r).max(0.0), (self.h - t - b).max(0.0)) }
}

/// What a column is.
#[derive(Clone, Debug, PartialEq)]
pub struct Col { pub id: String, pub ret: bool, pub holds_clips: bool }

/// What a rectangle is (and what a click there does).
#[derive(Clone, Debug, PartialEq)]
pub enum Hit {
    Head(usize),
    AddReturn,
    MainHead,
    /// A slot: column, scene row (None: the Add Scene row).
    Slot(usize, Option<usize>),
    /// A slot with nothing to hold (a return's or a group's column).
    Blank(usize),
    Scene(usize),
    AddScene,
    /// The empty slots drawn down to the mixer.
    Fill(usize),
    Stop(usize),
    StopAll,
    Grip,
    /// A strip: column (None: Main), compact.
    Strip(Option<usize>, bool),
    /// The columns' scrollbar under the strips (shown only when the columns don't all fit): its thumb.
    HScroll(R),
}

/// Which part of the view a rectangle scrolls with, so the painter can clip it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Region { Heads, Grid, Main, MainHead, Mixer, MainMixer }

#[derive(Clone, Debug, PartialEq)]
pub struct Item { pub r: R, pub hit: Hit, pub region: Region }

#[derive(Clone, Debug, Default)]
pub struct Layout {
    pub items: Vec<Item>,
    /// The regions' clip rectangles.
    pub heads: Option<R>, pub grid: Option<R>, pub main: Option<R>,
    /// The tracks' strips and Stop buttons (they scroll under the Main column, so they stop at its edge), and the
    /// whole band (Main's strip, Stop All Clips, the grip).
    pub mixer: Option<R>, pub mixer_all: Option<R>,
    pub mixer_h: f32,
    pub compact: bool,
    /// How far the content scrolls (max x, max y).
    pub max_scroll: (f32, f32),
}
impl Layout {
    pub fn region(&self, g: Region) -> Option<R> {
        match g { Region::Heads | Region::MainHead => self.heads, Region::Grid => self.grid, Region::Main => self.main, Region::Mixer => self.mixer, Region::MainMixer => self.mixer_all }
    }
    /// The topmost item under a point (the last painted wins), within its region.
    pub fn hit(&self, x: f32, y: f32) -> Option<&Item> {
        self.items.iter().rev().find(|it| it.r.contains(x, y) && self.region(it.region).is_none_or(|g| g.contains(x, y) || matches!(it.region, Region::MainHead)))
    }
}

pub struct Input<'a> {
    pub w: f32, pub h: f32,
    pub cols: &'a [Col],
    pub scenes: usize,
    pub add_return: bool,
    pub scroll: (f32, f32),
    pub mixer_h: f32,
}

/// The mixer's height on a window this tall: it gives way so two rows of slots always show (test rerun U4).
pub fn mixer_height(h: f32, wanted: f32, scenes: usize) -> f32 {
    let stop = if scenes > 0 { STOP_H } else { 0.0 };
    MIXER_MIN.max(wanted.min(h - HEAD_H - 2.0 * (SLOT_H + GAP) - GRIP_H - stop))
}

pub fn layout(i: &Input) -> Layout {
    let mut out = Layout { mixer_h: mixer_height(i.h, i.mixer_h, i.scenes), ..Default::default() };
    out.compact = out.mixer_h < COMPACT_BELOW;
    let main_w = MAIN + PAD; // the column plus the right padding
    let main_x = i.w - main_w; // the Main column's left edge (its cells start here)
    let left_w = (main_x - GAP).max(0.0); // what the columns scroll inside
    let stop = if i.scenes > 0 { STOP_H } else { 0.0 };
    let bottom_h = stop + GRIP_H + out.mixer_h;
    let grid_top = HEAD_H;
    let grid_h = (i.h - grid_top - bottom_h).max(0.0);
    let content_w = PAD + i.cols.len() as f32 * (COL + GAP) + if i.add_return { ADD_RETURN + GAP } else { 0.0 };
    let rows = i.scenes as f32 + 1.0; // the scenes and the Add Scene row
    let content_h = rows * (SLOT_H + GAP);
    out.max_scroll = ((content_w - left_w).max(0.0), (content_h - grid_h).max(0.0));
    let (sx, sy) = (i.scroll.0.clamp(0.0, out.max_scroll.0), i.scroll.1.clamp(0.0, out.max_scroll.1));

    out.heads = Some(R::new(0.0, 0.0, left_w, HEAD_H));
    out.grid = Some(R::new(0.0, grid_top, left_w, grid_h));
    out.main = Some(R::new(main_x, grid_top, main_w, grid_h));
    out.mixer = Some(R::new(0.0, i.h - bottom_h, left_w, bottom_h));
    out.mixer_all = Some(R::new(0.0, i.h - bottom_h, i.w, bottom_h));

    let col_x = |c: usize| PAD + c as f32 * (COL + GAP) - sx;
    let visible = |x: f32, w: f32| x + w >= 0.0 && x <= left_w;
    let row_y = |r: usize| grid_top + r as f32 * (SLOT_H + GAP) - sy;
    let row_on = |y: f32, h: f32| y + h >= grid_top && y <= grid_top + grid_h;
    let push = |out: &mut Layout, r: R, hit: Hit, region: Region| out.items.push(Item { r, hit, region });

    // Heads.
    for (c, _) in i.cols.iter().enumerate() {
        let x = col_x(c);
        if visible(x, COL) { push(&mut out, R::new(x, 2.0, COL, HEAD_BOX), Hit::Head(c), Region::Heads); }
    }
    if i.add_return {
        let x = col_x(i.cols.len());
        if visible(x, ADD_RETURN) { push(&mut out, R::new(x, 2.0, ADD_RETURN, HEAD_BOX), Hit::AddReturn, Region::Heads); }
    }
    push(&mut out, R::new(main_x, 2.0, MAIN, HEAD_BOX), Hit::MainHead, Region::MainHead);

    // Slots, scenes, the Add Scene row, and the fill below it.
    for r in 0..=i.scenes {
        let y = row_y(r);
        if !row_on(y, SLOT_H) { continue; }
        let scene = (r < i.scenes).then_some(r);
        for (c, col) in i.cols.iter().enumerate() {
            let x = col_x(c);
            if !visible(x, COL) { continue; }
            let hit = if col.holds_clips { Hit::Slot(c, scene) } else { Hit::Blank(c) };
            push(&mut out, R::new(x, y, COL, SLOT_H), hit, Region::Grid);
        }
        push(&mut out, R::new(main_x, y, MAIN, SLOT_H), scene.map_or(Hit::AddScene, Hit::Scene), Region::Main);
    }
    if i.scenes > 0 {
        let y = row_y(i.scenes + 1);
        let fh = grid_top + grid_h - y;
        if fh > 0.0 {
            for (c, col) in i.cols.iter().enumerate() {
                let x = col_x(c);
                if visible(x, COL) && col.holds_clips { push(&mut out, R::new(x, y, COL, fh), Hit::Fill(c), Region::Grid); }
            }
        }
    }

    // Stop row, grip, strips.
    let mut y = i.h - bottom_h;
    if i.scenes > 0 {
        for (c, col) in i.cols.iter().enumerate() {
            let x = col_x(c);
            if visible(x, COL) && col.holds_clips && !col.ret { push(&mut out, R::new(x, y + 3.0, COL, STOP_BOX), Hit::Stop(c), Region::Mixer); }
        }
        push(&mut out, R::new(main_x, y + 3.0, MAIN, STOP_BOX), Hit::StopAll, Region::MainMixer);
        y += STOP_H;
    }
    push(&mut out, R::new(0.0, y, i.w, GRIP_H), Hit::Grip, Region::MainMixer);
    y += GRIP_H;
    let sh = out.mixer_h - STRIP_PAD_TOP - STRIP_PAD_BOTTOM;
    let compact = out.compact;
    for (c, _) in i.cols.iter().enumerate() {
        let x = col_x(c);
        if visible(x, COL) { push(&mut out, R::new(x, y + STRIP_PAD_TOP, COL, sh), Hit::Strip(Some(c), compact), Region::Mixer); }
    }
    push(&mut out, R::new(main_x, y + STRIP_PAD_TOP, MAIN, sh), Hit::Strip(None, compact), Region::MainMixer);
    // The scrollbar, as Live's under its tracks: the thumb's width is the share of the columns in view.
    if out.max_scroll.0 > 0.0 && left_w > 0.0 {
        let track = R::new(0.0, i.h - SCROLLBAR_ABOVE_EDGE - SCROLLBAR_H, left_w, SCROLLBAR_H);
        let tw = (left_w * left_w / content_w).clamp(THUMB_MIN.min(left_w), left_w);
        let tx = sx / out.max_scroll.0 * (left_w - tw);
        push(&mut out, track, Hit::HScroll(R::new(tx, track.y, tw, SCROLLBAR_H)), Region::Mixer);
    }
    out
}

/// Where the columns scroll to while the scrollbar's thumb is dragged `dx` from where it was pressed at `s0`.
pub fn scroll_for_thumb(l: &Layout, s0: f32, dx: f32) -> f32 {
    let Some(it) = l.items.iter().find(|i| matches!(i.hit, Hit::HScroll(_))) else { return s0 };
    let Hit::HScroll(t) = it.hit else { return s0 };
    let room = (it.r.w - t.w).max(1.0);
    (s0 + dx / room * l.max_scroll.0).clamp(0.0, l.max_scroll.0)
}

// ---------- inside a strip ----------

/// A strip's parts, laid out from its rectangle (Live-style tall strip, or the compact boxes).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Part {
    Input, Output,
    /// Send knob and its pre-fader letter, by return index.
    Send(usize), SendPre(usize),
    Peak, Volume, Pan, Activator, Solo, Fader,
    /// Record Enable's dot under S (audio tracks only), and Main's Mono and Bypass in the place of the Input and Output.
    Arm, Mono, Bypass,
    /// The Main strip's name in place of the activator and S.
    Name,
}

pub const IO_H: f32 = 47.0; // Input and Output, one above the other
pub const SENDS_H: f32 = 34.0;
/// A tall strip's least height: 6 above, Input and Output, sends, peak and volume (44), pan with its words (42 with
/// the gap above), the activator (26), S (22) and Record Enable (26), 8 below.
pub const FULL_STRIP_H: f32 = 6.0 + IO_H + 6.0 + SENDS_H + 6.0 + 44.0 + 4.0 + 42.0 + 26.0 + 22.0 + ARM_ROW + 8.0;
/// Record Enable's row under S (22 and the 4 above it).
pub const ARM_ROW: f32 = 26.0;

/// The parts of a strip `r` with `sends` returns; `track`: false for Main, `pan`: false for a VCA.
pub fn strip_parts(r: R, compact: bool, track: bool, io: bool, sends: usize, pan: bool, arm: bool) -> Vec<(R, Part)> {
    let mut out = vec![];
    if compact {
        // Two columns of 22 px boxes, 4 apart; the meter takes 7 px on the right.
        let inner = r.inset(4.0, 4.0, 4.0 + 7.0 + 4.0, 4.0);
        let cw = (inner.w - 4.0) / 2.0;
        let cell = |i: usize| R::new(inner.x + (i % 2) as f32 * (cw + 4.0), inner.y + (i / 2) as f32 * 26.0, cw, 22.0);
        let mut i = 0;
        if track { out.push((cell(0), Part::Activator)); out.push((cell(1), Part::Solo)); } else { out.push((R::new(inner.x, inner.y, inner.w, 22.0), Part::Name)); }
        i += 2;
        out.push((cell(i), Part::Volume));
        if pan { out.push((cell(i + 1), Part::Pan)); }
        i += 2;
        if io { let c = cell(i); out.push((R::new(c.x, c.y, inner.w, 22.0), Part::Output)); i += 2; }
        if !track { out.push((cell(i), Part::Mono)); out.push((cell(i + 1), Part::Bypass)); i += 2; }
        if arm { out.push((cell(i), Part::Arm)); i += 1; }
        for s in 0..sends { out.push((cell(i + s), Part::Send(s))); }
        out.push((R::new(r.x + r.w - 4.0 - 7.0, r.y + 4.0, 7.0, r.h - 8.0), Part::Fader));
        return out.into_iter().filter(|(b, _)| b.y + b.h <= r.y + r.h).collect();
    }
    let inner = r.inset(6.0, 6.0, 6.0, 8.0);
    let mut y = inner.y;
    if io {
        out.push((R::new(inner.x, y, inner.w, 22.0), Part::Input));
        out.push((R::new(inner.x, y + 25.0, inner.w, 22.0), Part::Output));
    } else if !track {
        let w = (inner.w - 4.0) / 2.0;
        out.push((R::new(inner.x, y, w, 22.0), Part::Mono));
        out.push((R::new(inner.x + w + 4.0, y, w, 22.0), Part::Bypass));
    }
    y += IO_H + 6.0;
    // Send knobs centered in their row, 24 px each, 4 apart.
    let sw = sends as f32 * 24.0 + sends.saturating_sub(1) as f32 * 4.0;
    for s in 0..sends {
        let x = inner.x + (inner.w - sw) / 2.0 + s as f32 * 28.0;
        out.push((R::new(x, y, 24.0, 24.0), Part::Send(s)));
        out.push((R::new(x + 6.0, y + 23.0, 12.0, 12.0), Part::SendPre(s)));
    }
    y += SENDS_H + 6.0;
    let bottom = inner.y + inner.h;
    let colw = 52.0;
    out.push((R::new(inner.x, y, colw, 18.0), Part::Peak));
    out.push((R::new(inner.x, y + 22.0, colw, 22.0), Part::Volume));
    // From the bottom up: S, the activator (or Main's name), pan.
    let mut b = bottom;
    if track {
        // A strip with no Record Enable (a return, a VCA, a group) keeps its room, so pan, the activator and S sit on
        // the same rows as every track's (Live). A mixer too short for the row drops it on every strip alike.
        if r.h >= FULL_STRIP_H {
            b -= 22.0;
            if arm { out.push((R::new(inner.x, b, colw, 22.0), Part::Arm)); }
            b -= 4.0;
        }
        b -= 22.0; out.push((R::new(inner.x, b, colw, 22.0), Part::Solo));
        b -= 26.0; out.push((R::new(inner.x, b, colw, 22.0), Part::Activator));
    } else {
        b -= 22.0; out.push((R::new(inner.x, b, colw, 22.0), Part::Name));
    }
    if pan {
        b -= 4.0 + 26.0 + 12.0;
        out.push((R::new(inner.x + (colw - 26.0) / 2.0, b, 26.0, 26.0), Part::Pan));
    }
    out.push((R::new(inner.x + colw + 6.0, y, inner.w - colw - 6.0, (bottom - y).max(0.0)), Part::Fader));
    out.into_iter().filter(|(p, _)| p.y >= r.y && p.y + p.h <= r.y + r.h + 0.5).collect()
}

/// The fader's travel inside its part: the track 26 px wide with 4 px kept at each end for the thumb.
pub fn fader_track(f: R) -> R { R::new(f.x, f.y + 4.0, 26.0, (f.h - 8.0).max(1.0)) }

#[cfg(test)]
mod tests {
    use super::*;
    fn cols(n: usize) -> Vec<Col> { (0..n).map(|i| Col { id: format!("t{i}"), ret: false, holds_clips: true }).collect() }

    #[test]
    fn only_whats_in_view() {
        let c = cols(100);
        let l = layout(&Input { w: 1280.0, h: 800.0, cols: &c, scenes: 80, add_return: true, scroll: (0.0, 0.0), mixer_h: MIXER_DEFAULT });
        let heads = l.items.iter().filter(|i| matches!(i.hit, Hit::Head(_))).count();
        assert!(heads < 12, "{heads} heads laid out");
        assert!(l.items.len() < 400, "{} items", l.items.len()); // 18 pt rows: more of them in view, still not 8,000
        assert!(l.max_scroll.0 > 10_000.0 && l.max_scroll.1 > 1000.0);
    }

    #[test]
    fn hits() {
        let c = cols(3);
        let l = layout(&Input { w: 1000.0, h: 700.0, cols: &c, scenes: 2, add_return: false, scroll: (0.0, 0.0), mixer_h: MIXER_DEFAULT });
        let slot = l.items.iter().find(|i| i.hit == Hit::Slot(1, Some(0))).unwrap();
        assert_eq!(l.hit(slot.r.x + 5.0, slot.r.y + 5.0).unwrap().hit, Hit::Slot(1, Some(0)));
        let main = l.items.iter().find(|i| i.hit == Hit::Scene(1)).unwrap();
        assert_eq!(main.r.x + MAIN + PAD, 1000.0);
        assert!(l.items.iter().any(|i| i.hit == Hit::StopAll));
        assert!(!l.compact);
        // A track's strip scrolled under the Main column is cut at its edge; Main's own strip is not.
        let main_strip = l.items.iter().find(|i| i.hit == Hit::Strip(None, false)).unwrap();
        assert!(l.region(Region::Mixer).unwrap().x + l.region(Region::Mixer).unwrap().w <= main_strip.r.x);
        assert!(l.hit(main_strip.r.x + 10.0, main_strip.r.y + 10.0).is_some_and(|i| i.hit == Hit::Strip(None, false)));
        // A short window: the mixer gives way, then turns compact.
        let l = layout(&Input { w: 1000.0, h: 280.0, cols: &c, scenes: 2, add_return: false, scroll: (0.0, 0.0), mixer_h: MIXER_DEFAULT });
        assert!(l.compact && l.mixer_h >= MIXER_MIN);
    }

    #[test]
    fn strip_parts_fit() {
        let r = R::new(0.0, 0.0, COL, 289.0);
        let p = strip_parts(r, false, true, true, 2, true, true);
        for want in [Part::Input, Part::Output, Part::Send(1), Part::Peak, Part::Volume, Part::Pan, Part::Activator, Part::Solo, Part::Arm, Part::Fader] {
            assert!(p.iter().any(|(_, x)| *x == want), "{want:?} missing");
        }
        let p = strip_parts(R::new(0.0, 0.0, COL, 120.0), true, true, true, 4, true, true);
        assert!(p.iter().any(|(_, x)| *x == Part::Activator));
    }

    #[test]
    fn a_tall_strip_never_draws_one_part_over_another() {
        // Every mixer height that keeps the tall strip, with the most a strip holds: nothing overlaps (pan used to sit
        // on the volume box between 214 and 282 points of mixer).
        let mut h = COMPACT_BELOW;
        while h < 400.0 {
            let r = R::new(0.0, 0.0, COL, h - STRIP_PAD_TOP - STRIP_PAD_BOTTOM);
            let p: Vec<_> = strip_parts(r, false, true, true, 4, true, true).into_iter().filter(|(_, x)| !matches!(x, Part::Fader | Part::SendPre(_))).collect();
            for (i, (a, pa)) in p.iter().enumerate() {
                // Pan's words hang 12 under its knob.
                let ah = if *pa == Part::Pan { a.h + 12.0 } else { a.h };
                for (b, pb) in &p[i + 1..] {
                    let bh = if *pb == Part::Pan { b.h + 12.0 } else { b.h };
                    let apart = a.x + a.w <= b.x || b.x + b.w <= a.x || a.y + ah <= b.y || b.y + bh <= a.y;
                    assert!(apart, "{pa:?} {a:?} over {pb:?} {b:?} at mixer {h}");
                }
            }
            for want in [Part::Peak, Part::Volume, Part::Pan, Part::Activator, Part::Solo] {
                assert!(p.iter().any(|(_, x)| *x == want), "{want:?} missing at mixer {h}");
            }
            // Record Enable only once its row fits.
            assert_eq!(p.iter().any(|(_, x)| *x == Part::Arm), r.h >= FULL_STRIP_H, "Record Enable at mixer {h}");
            h += 1.0;
        }
        let l = layout(&Input { w: 1000.0, h: 700.0, cols: &cols(3), scenes: 2, add_return: false, scroll: (0.0, 0.0), mixer_h: COMPACT_BELOW - 1.0 });
        assert!(l.compact);
    }

    #[test]
    fn the_scrollbar_shows_only_when_the_columns_dont_fit_and_follows_the_scroll() {
        let bar = |l: &Layout| l.items.iter().find_map(|i| match i.hit { Hit::HScroll(t) => Some((i.r, t)), _ => None });
        let few = layout(&Input { w: 1440.0, h: 900.0, cols: &cols(3), scenes: 2, add_return: true, scroll: (0.0, 0.0), mixer_h: MIXER_DEFAULT });
        assert!(bar(&few).is_none());
        let at = |sx: f32| layout(&Input { w: 1000.0, h: 900.0, cols: &cols(30), scenes: 2, add_return: true, scroll: (sx, 0.0), mixer_h: MIXER_DEFAULT });
        let (track, t0) = bar(&at(0.0)).expect("a scrollbar with 30 columns");
        assert_eq!(t0.x, 0.0);
        assert!(t0.w >= THUMB_MIN && t0.w < track.w);
        assert_eq!(track.h, SCROLLBAR_H);
        let end = at(1.0e6);
        let (_, t1) = bar(&end).unwrap();
        assert!((t1.x + t1.w - track.w).abs() < 0.01, "at the end the thumb meets the right edge");
        // Dragging the thumb the whole way scrolls the whole way.
        assert!((scroll_for_thumb(&at(0.0), 0.0, track.w - t0.w) - end.max_scroll.0).abs() < 0.5);
        // It sits under the strips, inside their bottom padding.
        let strip = at(0.0).items.iter().find(|i| matches!(i.hit, Hit::Strip(Some(_), _))).unwrap().r;
        assert!(track.y >= strip.y + strip.h && track.y + track.h <= 900.0 - 6.0, "under the strips, clear of the Detail View's edge");
    }

    #[test]
    fn a_return_lines_its_rows_up_with_the_tracks() {
        let r = R::new(0.0, 0.0, COL, 289.0);
        let track = strip_parts(r, false, true, true, 2, true, true);
        let ret = strip_parts(r, false, true, false, 0, true, false);
        for part in [Part::Pan, Part::Activator, Part::Solo, Part::Peak, Part::Volume, Part::Fader] {
            let at = |p: &[(R, Part)]| p.iter().find(|(_, x)| *x == part).map(|(b, _)| b.y);
            assert_eq!(at(&track), at(&ret), "{part:?}");
        }
    }
}
