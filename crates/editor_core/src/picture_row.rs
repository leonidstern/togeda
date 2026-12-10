//! The picture track's row under the ruler (web ui/Picture.tsx PictureRow, canvas.ts drawPicture, pictureEdit.ts
//! rulerTc; Pro Tools' video track in Frames View): a header laid out like a track's, the name with the cut playing, a
//! line each for the file, its rate and size, where it starts and the guide audio, and on the right Show and Lock over
//! this person's offset and the Sync box; then the filmstrip along the timeline with the cut marks. Geometry, words
//! and the ruler's timecode here; no window.
use crate::header as hd;
use crate::panels::timecode::{frames_to_tc, nominal, Rate};

/// The row's height: a track's (Leo 2026-12-05, "do recs" A on the picture track page: the header on the tracks' grid).
pub const H: f32 = 64.0;
/// The gap above and below the filmstrip.
pub const PAD: f32 = 3.0;
/// A cut mark's tick at the strip's top and bottom (K5).
pub const CUT_TICK: f32 = 6.0;
/// Room for the word "Picture" before the cut chip.
pub const NAME_W: f32 = 44.0;
/// The third line's top (a track's "+ Add Plug-in" line).
pub const LINE3: f32 = 2.0 * hd::ROW + 4.0;

/// A part of the header a press can land on. `Rate` is the third line when it shows the rate; `Pass` and `Pops` when
/// it shows a warning instead.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part { Cut, Chat, Name, Rate, Show, Lock, Offset, Sync, Pass, Pops }

/// Where each part is, from the header's top left: (part, x, y, w, h). The header is a track's (header.rs): the name
/// with the cut as a chip, Chat, and Show | Lock where M S R sit; the file as a chooser where Out sits, the offset and
/// Sync where volume and pan sit; the third line (`line3`: the rate, or a warning that presses) where "+ Add Plug-in" sits.
pub fn parts(cut_w: f32, line3: Option<Part>) -> Vec<(Part, f32, f32, f32, f32)> {
    let mut out = vec![
        (Part::Cut, hd::BODY_X + NAME_W, hd::NAME_DY.0 + hd::CHIP_DY, cut_w, hd::CHIP_H),
        (Part::Chat, hd::chat().0, hd::chat().1, hd::chat().2, hd::chat().3),
        (Part::Show, hd::mono().0, hd::mono().1, hd::mono().2, hd::mono().3),
        (Part::Lock, hd::bypass().0, hd::bypass().1, hd::bypass().2, hd::bypass().3),
        (Part::Name, hd::BODY_X, hd::vol().1, hd::body_r() - hd::BODY_X, hd::vol().3),
        (Part::Offset, hd::vol().0, hd::vol().1, hd::vol().2, hd::vol().3),
        (Part::Sync, hd::pan().0, hd::pan().1, hd::pan().2, hd::pan().3),
    ];
    if let Some(p) = line3 { out.push((p, hd::BODY_X, LINE3, hd::pan().0 + hd::pan().2 - hd::BODY_X, hd::vol().3)); }
    out
}

/// The part under (x, y), from the header's top left.
pub fn part_at(x: f32, y: f32, cut_w: f32, line3: Option<Part>) -> Option<Part> {
    parts(cut_w, line3).into_iter().find(|&(_, px, py, pw, ph)| x >= px && x < px + pw && y >= py && y < py + ph).map(|p| p.0)
}

/// The cut chip's width: its label and the ▾.
pub fn cut_w(label: &str) -> f32 { (label.chars().count() as f32 * 6.5 + 20.0).clamp(24.0, 90.0) }


/// The floating picture window's title bar: one line of 26 px when the window is 560 wide or more, else two.
pub fn bar_h(w: f32) -> f32 { if w >= 560.0 { 26.0 } else { 52.0 } }
/// The widest window that fits a room `room_w` x `room_h` with its title bar (Picture.tsx maxIn).
pub fn max_in(room_w: f32, room_h: f32, aspect: f32) -> f32 {
    let wide = room_w.min((room_h - 26.0) * aspect);
    (if wide >= 560.0 { wide } else { room_w.min((room_h - 52.0) * aspect).min(559.0) }).max(1.0)
}
/// A width kept between 200 (or what fits) and the widest that fits.
pub fn fit_w(w: f32, max_w: f32) -> f32 { max_w.min(200.0).max(w.min(max_w)) }
/// Where the floating window goes in its room, from the kept box (x below 0: the right edge, y below 0: under the ruler and the picture track):
/// (x, y, w, h), the height with the title bar.
pub fn place(b: (f32, f32, f32), room_w: f32, room_h: f32, aspect: f32) -> (f32, f32, f32, f32) {
    let w = fit_w(b.2, max_in(room_w, room_h, aspect));
    // Under 560 the title bar takes two lines: the picture gets that much less height.
    let w = if w < 560.0 { w.min(((room_h - 52.0) * aspect).max(1.0)) } else { w };
    let h = w / aspect + bar_h(w);
    let x = if b.0 < 0.0 { (room_w - w - 24.0).max(0.0) } else { b.0.min(room_w - w).max(0.0) };
    let y = if b.1 < 0.0 { 168.0f32.min((room_h - h).max(0.0)) } else { b.1.min(room_h - h).max(0.0) };
    (x, y, w, h)
}
/// The window's box after a drag on an edge or corner (`edge` has n, s, e, w) by (dx, dy) from `start` (x, y, w, h):
/// it keeps the picture's shape, grows by whichever side pulls further, and the opposite edge stays put.
pub fn resize(edge: &str, start: (f32, f32, f32, f32), dx: f32, dy: f32, max_w: f32, aspect: f32) -> (f32, f32, f32) {
    let by_x = if edge.contains('e') { Some(dx) } else if edge.contains('w') { Some(-dx) } else { None };
    let by_y = if edge.contains('s') { Some(dy * aspect) } else if edge.contains('n') { Some(-dy * aspect) } else { None };
    let grow = match (by_x, by_y) { (Some(a), Some(b)) => if a.abs() > b.abs() { a } else { b }, (Some(a), None) | (None, Some(a)) => a, _ => 0.0 };
    let nw = fit_w(start.2 + grow, max_w);
    let nh = nw / aspect + bar_h(nw);
    (if edge.contains('w') { start.0 + start.2 - nw } else { start.0 }, if edge.contains('n') { start.1 + start.3 - nh } else { start.1 }, nw)
}

/// "+0 f", "+2 f", "−3 f" (Picture.tsx fmtOffset).
pub fn offset_text(frames: f64) -> String {
    let n = frames.round() as i64;
    format!("{}{} f", if n < 0 { "−" } else { "+" }, n.abs())
}

/// The filmstrip's tiles in view: each as wide as the picture is at the strip's height (at least 16 px), from the
/// picture's first frame. `x_of` turns seconds of the project into x; `first_x`/`last_x` are the picture's ends and
/// `left`/`right` the lanes' edges. Each tile gets the picture's frame at its left edge, whole frames so scrolling
/// reuses them: (x, frame).
/// Zoomed in so far that one frame is wider than a tile (`x_of_frame` gives a frame's left edge), every frame starts its
/// own tiles at its own place and repeats until the next one, so a frame's picture lines up with its time and the
/// ruler, as Pro Tools' frame view does; the next frame's first tile covers what the last one ran past.
pub fn frame_tiles(start_x: f32, end_x: f32, left: f32, right: f32, tile_w: f32, frame_at_x: impl Fn(f32) -> i64, x_of_frame: impl Fn(i64) -> f32) -> Vec<(f32, i64)> {
    let tw = tile_w.max(16.0);
    let mid = frame_at_x(((left + right) / 2.0).clamp(start_x, end_x)).max(0);
    if x_of_frame(mid + 1) - x_of_frame(mid) < tw {
        return tiles(start_x, end_x, left, right, tile_w, frame_at_x);
    }
    let mut out = Vec::new();
    let mut f = frame_at_x(left.max(start_x) + 0.5).max(0);
    loop {
        let (fs, fe) = (x_of_frame(f), x_of_frame(f + 1).min(end_x));
        if fs > right.min(end_x) || out.len() > 400 { break; }
        let mut x = fs;
        while x < fe && x <= right {
            if x + tw >= left { out.push((x, f)); }
            x += tw;
        }
        f += 1;
    }
    out
}

pub fn tiles(start_x: f32, end_x: f32, left: f32, right: f32, tile_w: f32, frame_at_x: impl Fn(f32) -> i64) -> Vec<(f32, i64)> {
    let tw = tile_w.max(16.0);
    let mut out = Vec::new();
    let k0 = ((left - start_x) / tw).floor().max(0.0) as i64;
    for k in k0.. {
        let x = start_x + k as f32 * tw;
        if x > right.min(end_x) || out.len() > 400 { break; }
        out.push((x, frame_at_x(x + 0.5).max(0)));
    }
    out
}

/// One label on the ruler's play strip: where (seconds of the project) and the timecode.
#[derive(Clone, Debug, PartialEq)]
pub struct TcMark { pub secs: f64, pub label: String }

const FRAME_STEPS: [i64; 5] = [1, 2, 5, 10, 15];
const SECOND_STEPS: [i64; 11] = [1, 2, 5, 10, 15, 30, 60, 120, 300, 600, 1800];

/// Timecode labels for the ruler between project seconds `t0` and `t1`, at least `min_secs` apart: whole seconds (or
/// frames zoomed in) of the picture's clock (pictureEdit.ts rulerTc). `at` is where the first frame plays, `tc` its
/// timecode in frames.
pub fn ruler_tc(t0: f64, t1: f64, min_secs: f64, at: f64, tc: f64, rate: Rate) -> Vec<TcMark> {
    let fps = rate.fps.max(1.0);
    let n = nominal(fps).max(1);
    let min_frames = min_secs * fps;
    let step = FRAME_STEPS.iter().copied().find(|&f| f as f64 >= min_frames)
        .unwrap_or_else(|| SECOND_STEPS.iter().copied().find(|&s| (s * n) as f64 >= min_frames).unwrap_or(3600) * n);
    let tc = tc.round() as i64;
    let f0 = ((t0 - at) * fps).floor() as i64 + tc;
    let f1 = ((t1 - at) * fps).ceil() as i64 + tc;
    let mut out = Vec::new();
    let mut f = f0.div_euclid(step) * step;
    if f < f0 { f += step; }
    while f <= f1 && out.len() < 400 {
        if f >= 0 { out.push(TcMark { secs: at + (f - tc) as f64 / fps, label: frames_to_tc(f as f64, rate) }); }
        f += step;
    }
    out
}

/// The picture's ticks on the ruler, project seconds (Leo 2026-12-05, "do recs" D1 on the picture track page): no labels
/// (they sat on the bar numbers in warning yellow; the toolbar's display says the timecode), one tick at each whole
/// minute of the picture's clock, sparser when zoomed out so ticks stay `min_secs` apart.
pub fn ruler_ticks(t0: f64, t1: f64, min_secs: f64, at: f64, tc: f64, rate: Rate) -> Vec<f64> {
    ruler_tc(t0, t1, min_secs.max(60.0), at, tc, rate).into_iter().map(|m| m.secs).collect()
}

/// The text over the strip when the picture isn't on this computer (pictureEdit.ts linkText): what to do in words.
pub fn not_here_text(name: &str, mine: bool, by: &str, fetching: Option<f64>) -> String {
    if let Some(p) = fetching { return format!("Downloading the picture{}. The audio plays as normal.", if p > 0.0 { format!(", {}%", (p * 100.0).round()) } else { String::new() }); }
    if mine { return format!("{name} · You added this video on another computer. Link it here to see the picture. The audio plays as normal."); }
    format!("{by} hasn't shared the picture yet. The audio plays as normal.")
}

#[cfg(test)]
mod tests {
    use super::*;

    const R24: Rate = Rate { fps: 24.0, df: false };

    #[test]
    fn ruler_ticks_only_at_whole_minutes() {
        // A picture starting at 01:00:00:00, two seconds into the project; zoomed in, still only minutes.
        let t = ruler_ticks(0.0, 200.0, 1.0, 2.0, 86400.0, R24);
        assert_eq!(t, vec![2.0, 62.0, 122.0, 182.0]);
        // Zoomed out, every other minute at least 100 s apart.
        assert_eq!(ruler_ticks(0.0, 300.0, 100.0, 2.0, 86400.0, R24), vec![2.0, 122.0, 242.0]);
    }

    #[test]
    fn offsets_read_as_frames() {
        assert_eq!(offset_text(0.0), "+0 f");
        assert_eq!(offset_text(2.0), "+2 f");
        assert_eq!(offset_text(-3.0), "−3 f");
    }

    #[test]
    fn ruler_timecode_on_whole_seconds() {
        // The picture at 2 s of the project, starting 01:00:00:00; labels at least 4 s apart: every 5 seconds.
        let m = ruler_tc(0.0, 20.0, 4.0, 2.0, 86400.0, R24);
        assert_eq!(m[0], TcMark { secs: 2.0, label: "01:00:00:00".into() });
        assert_eq!(m[1].label, "01:00:05:00");
        assert!((m[1].secs - 7.0).abs() < 1e-9);
        // Zoomed in: every frame.
        let m = ruler_tc(2.0, 2.2, 0.01, 2.0, 86400.0, R24);
        assert_eq!(m[1].label, "01:00:00:01");
        // Nothing before timecode zero.
        assert!(ruler_tc(0.0, 5.0, 1.0, 10.0, 0.0, R24).iter().all(|m| m.secs >= 10.0));
    }

    #[test]
    fn tiles_cover_the_view_from_the_first_frame() {
        // The picture from x 100 to 1000, tiles 50 wide, the lanes 0..400: tiles at 100, 150 … 400.
        let t = tiles(100.0, 1000.0, 0.0, 400.0, 50.0, |x| ((x - 100.0) / 10.0) as i64);
        assert_eq!(t.first(), Some(&(100.0, 0)));
        assert_eq!(t.last().map(|t| t.0), Some(400.0));
        // Scrolled: the first tile is the one at the left edge, on the same grid.
        let t = tiles(-1000.0, 1000.0, 0.0, 100.0, 50.0, |_| 1);
        assert_eq!(t.first().map(|t| t.0), Some(0.0));
    }

    #[test]
    fn zoomed_past_a_frame_each_frame_starts_at_its_own_time() {
        // Frames 130 wide, tiles 50: frame 0 at 0, 50, 100; frame 1 at 130, 180, 230; frame 2 at 260 …
        let t = frame_tiles(0.0, 10_000.0, 0.0, 300.0, 50.0, |x| (x / 130.0).floor() as i64, |f| f as f32 * 130.0);
        assert_eq!(t, vec![(0.0, 0), (50.0, 0), (100.0, 0), (130.0, 1), (180.0, 1), (230.0, 1), (260.0, 2)]);
        // Scrolled into frame 3 (390..520): its tile that reaches the left edge, then on.
        let t = frame_tiles(0.0, 10_000.0, 450.0, 600.0, 50.0, |x| (x / 130.0).floor() as i64, |f| f as f32 * 130.0);
        assert_eq!(t.first(), Some(&(440.0, 3)));
        assert_eq!(t.iter().find(|t| t.1 == 4).map(|t| t.0), Some(520.0));
        // Frames narrower than a tile: the plain strip, a tile every 50.
        let t = frame_tiles(0.0, 10_000.0, 0.0, 200.0, 50.0, |x| (x / 10.0) as i64, |f| f as f32 * 10.0);
        assert_eq!(t.iter().map(|t| t.0).collect::<Vec<_>>(), vec![0.0, 50.0, 100.0, 150.0, 200.0]);
    }

    #[test]
    fn the_window_fits_its_room_and_keeps_its_shape() {
        // A width under 560 has the two-line bar: it still fits a short room.
        let (_, _, w, h) = place((0.0, 0.0, 550.0), 900.0, 350.0, 16.0 / 9.0);
        assert!(h <= 350.0 + 0.01 && w < 560.0, "{w} {h}");
        let a = 16.0 / 9.0;
        // At first at the right edge, 560 wide with the one-line bar.
        let (x, _, w, h) = place((-1.0, -1.0, 560.0), 1400.0, 800.0, a);
        assert_eq!((x, w, h), (1400.0 - 560.0 - 24.0, 560.0, 560.0 / a + 26.0));
        // Never wider than the room, never under 200.
        assert!(place((0.0, 0.0, 5000.0), 900.0, 600.0, a).2 <= 900.0);
        assert_eq!(place((0.0, 0.0, 50.0), 900.0, 600.0, a).2, 200.0);
        // The left edge dragged left grows it and keeps the right edge.
        let (nx, _, nw) = resize("w", (500.0, 100.0, 400.0, 400.0 / a + 52.0), -100.0, 0.0, 2000.0, a);
        assert_eq!((nx + nw, nw), (900.0, 500.0));
        // The top dragged up grows it by the height and keeps the bottom.
        let s = (500.0, 300.0, 400.0, 400.0 / a + 52.0);
        let (_, ny, nw) = resize("n", s, 0.0, -90.0, 2000.0, a);
        assert!((ny + nw / a + bar_h(nw) - (s.1 + s.3)).abs() < 1e-3 && nw > 400.0);
    }

    /// A: the header on a track's grid: Show and Lock where M and S sit, the offset and Sync where volume and pan sit,
    /// the file where Out sits, and the third line presses only when it says something to press.
    #[test]
    fn presses_land_on_their_parts() {
        let at = |r: (f32, f32, f32, f32)| (r.0 + 2.0, r.1 + 2.0);
        let p = |xy: (f32, f32), l3| part_at(xy.0, xy.1, 30.0, l3);
        assert_eq!(p(at(hd::mono()), Some(Part::Rate)), Some(Part::Show));
        assert_eq!(p(at(hd::bypass()), Some(Part::Rate)), Some(Part::Lock));
        assert_eq!(p(at(hd::vol()), Some(Part::Rate)), Some(Part::Offset));
        assert_eq!(p(at(hd::pan()), Some(Part::Rate)), Some(Part::Sync));
        assert_eq!(p(at(hd::io_rect(0.0, hd::vol().1)), Some(Part::Rate)), Some(Part::Name));
        assert_eq!(p((hd::BODY_X + 2.0, LINE3 + 4.0), Some(Part::Pass)), Some(Part::Pass));
        assert_eq!(p((hd::BODY_X + 2.0, LINE3 + 4.0), None), None);
        assert!(LINE3 + hd::vol().3 <= H, "three lines fit a track's height");
    }
}
