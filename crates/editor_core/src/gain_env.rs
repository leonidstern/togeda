//! A clip's gain line (web model.ts `GainPt`, `gainLineDb`, `tidyGainPts`; ui/ClipEditor.tsx gain points): points
//! `gp` = (source frame, dB on top of the clip's gain), straight in dB between them, flat before the first and after
//! the last. Click on the line adds a point, a drag moves it (between its neighbors in time, anywhere on the dB
//! scale), double-click or Delete removes it; with no points a drag moves the whole line (the clip's gain).
use crate::clipprops::{GAIN_MAX, GAIN_MIN};

pub type Pt = (f64, f64);
/// Most points a clip keeps (GAIN_PTS_MAX).
pub const MAX_PTS: usize = 1000;
/// How near a point, in px, a press grabs it, and how near the line a press adds one or moves the line.
/// Both `hit::REACH` (Leo 2026-12-04, hit size).
pub const GRAB_PX: f32 = crate::hit::REACH;
pub const LINE_PX: f32 = crate::hit::REACH;

/// The line's dB (gain included) at source frame `f`.
pub fn line_db(gain_db: f64, gp: &[Pt], f: f64) -> f64 { project::gain_line_db(gain_db, gp, f) }

/// The source frame a timeline tick plays (inside the clip), for a point added from the timeline's menu.
pub fn frame_at_tick(song: &project::Song, c: &project::types::Clip, tick: f64) -> f64 {
    c.span.o + project::edit::ticks_to_src(song, c, (tick - c.span.s).max(0.0), c.span.o)
}

/// The relative dB a point may hold: any gain on the scale (GAIN_MIN..GAIN_MAX) over any clip gain on it.
pub const REL_MIN: f64 = GAIN_MIN - GAIN_MAX;
pub const REL_MAX: f64 = GAIN_MAX - GAIN_MIN;

/// Sorted by frame, one point a frame, frames whole and dB to 0.1 within the scale.
pub fn tidy(pts: &[Pt]) -> Vec<Pt> {
    let mut v = pts.to_vec();
    v.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut out: Vec<Pt> = vec![];
    for (f, db) in v {
        let p = (f.round().max(0.0), (db.clamp(REL_MIN, REL_MAX) * 10.0).round() / 10.0);
        match out.last_mut() { Some(l) if l.0 == p.0 => *l = p, _ => out.push(p) }
    }
    out.truncate(MAX_PTS);
    out
}

/// The point list after a click at source frame `f`: a point where the line already is. None at the limit.
pub fn added(gain_db: f64, gp: &[Pt], f: f64) -> Option<Vec<Pt>> {
    if gp.len() >= MAX_PTS { return None; }
    let mut v = gp.to_vec();
    v.push((f.round(), line_db(gain_db, gp, f.round()) - gain_db));
    Some(tidy(&v))
}

/// Without point `i`.
pub fn removed(gp: &[Pt], i: usize) -> Vec<Pt> { gp.iter().enumerate().filter(|(j, _)| *j != i).map(|(_, p)| *p).collect() }

/// Point `i` dragged to source frame `f` and `db` (gain included): between its neighbors (a frame off), and `max`
/// frames at most (the file's end).
pub fn moved(gain_db: f64, gp: &[Pt], i: usize, f: f64, db: f64, max: f64) -> Vec<Pt> {
    let lo = if i > 0 { gp[i - 1].0 + 1.0 } else { 0.0 };
    let hi = if i + 1 < gp.len() { gp[i + 1].0 - 1.0 } else { max };
    let f = f.clamp(lo, hi.max(lo));
    let rel = ((db.clamp(GAIN_MIN, GAIN_MAX) - gain_db) * 10.0).round() / 10.0;
    gp.iter().enumerate().map(|(j, p)| if j == i { (f.round(), rel) } else { *p }).collect()
}

/// The dB under a y in the pane (`top` and `bottom` are the waveform's edges): the scale runs bottom to top.
pub fn db_at(y: f32, top: f32, bottom: f32) -> f64 {
    (GAIN_MIN + ((bottom - y) / (bottom - top).max(1.0)) as f64 * (GAIN_MAX - GAIN_MIN)).clamp(GAIN_MIN, GAIN_MAX)
}
/// The y of a dB (the inverse).
pub fn y_of(db: f64, top: f32, bottom: f32) -> f32 {
    bottom - ((db.clamp(GAIN_MIN, GAIN_MAX) - GAIN_MIN) / (GAIN_MAX - GAIN_MIN)) as f32 * (bottom - top)
}

/// The point nearest the press within GRAB_PX (squared distance in px, as the web's 36).
pub fn point_at(pts: &[(f32, f32)], x: f32, y: f32) -> Option<usize> {
    pts.iter().enumerate().map(|(i, p)| (i, (p.0 - x).powi(2) + (p.1 - y).powi(2))).filter(|d| d.1 <= GRAB_PX * GRAB_PX).min_by(|a, b| a.1.total_cmp(&b.1)).map(|d| d.0)
}

/// Fades' curve diamond (ClipEditor `diamond`): the middle of a fade's curve in the pane, kept 6 px inside.
pub fn diamond(x0: f32, x1: f32, shape: &project::Shape, top: f32, bottom: f32) -> (f32, f32) {
    let y = bottom - shape.gain(0.5) as f32 * (bottom - top);
    ((x0 + x1) * 0.5, y.clamp(top + 6.0, (bottom - 6.0).max(top + 6.0)))
}
/// A diamond dragged: `from` is the shape's value (-1..1, 0 straight) when the press began and `dy` how far down the
/// pointer went. Up is a fast start, down a slow one; Shift is finer; near straight is straight.
pub fn bend_of(from: f64, dy: f32, fine: bool) -> project::Shape {
    let mut v = (from - dy as f64 / if fine { 240.0 } else { 60.0 }).clamp(-1.0, 1.0);
    if v.abs() < 0.04 { v = 0.0; }
    if v == 0.0 { project::Shape::Lin } else { project::Shape::Bend((v * 100.0).round() / 100.0) }
}
/// A fade shape after its diamond went `dy` px down from the press: unchanged when it did not go up or down at all
/// (a sideways move must not straighten an equal-power fade).
pub fn bend_shape(now: &project::Shape, dy: f32, fine: bool) -> project::Shape {
    if dy == 0.0 { now.clone() } else { bend_of(bend_value(now), dy, fine) }
}
/// The whole line dragged: the clip's gain `gain0` plus how far the pointer went from `y0` on the dB scale, to 0.1.
pub fn shifted(gain0: f64, y0: f32, y: f32, top: f32, bottom: f32) -> f64 {
    ((gain0 + db_at(y, top, bottom) - db_at(y0, top, bottom)).clamp(GAIN_MIN, GAIN_MAX) * 10.0).round() / 10.0
}
/// A shape's value for `bend_of` (straight is 0; equal power is matched at its middle).
pub fn bend_value(s: &project::Shape) -> f64 { match s { project::Shape::Bend(b) => *b, project::Shape::Eqp => 0.5, _ => 0.0 } } // a bend of 0.5 is as loud at the middle (0.5^0.5) as equal power

fn db(v: f64) -> String { crate::session_info::fmt_db(v, "dB") }

/// What the pointer is over in the Clip View's waveform, for the info bar (web ClipEditor gainWords).
pub enum Over { Point(f64), Line { gain: f64, points: bool }, Ruler { zoomed: bool }, Wave { zoomed: bool } }

/// The hover words (Mac key names).
pub fn hover_words(o: &Over) -> String {
    match o {
        Over::Point(d) => format!("Gain point {}: drag to move it · double-click or Option-click: remove it", db(*d)),
        Over::Line { gain, points } => format!("Clip gain {}: click to add a point · drag up or down to move the whole line{}", db(*gain), if *points { "" } else { " · double-click: 0 dB" }),
        Over::Ruler { zoomed } => format!("Bar numbers: click to move the playhead · drag down to zoom in, up to zoom out{}", if *zoomed { " · double-click: the whole clip" } else { "" }),
        Over::Wave { zoomed } => format!("Drag to select time on the clip · Cmd+scroll or pinch to zoom{}", if *zoomed { " · scroll to move along" } else { "" }),
    }
}

/// The readout while a gain point or the whole line is dragged.
pub fn drag_words(point: Option<f64>, line: Option<(f64, bool)>) -> String {
    match (point, line) {
        (Some(d), _) => format!("Gain point {}", db(d)),
        (_, Some((g, pts))) => format!("Clip gain {}{}", db(g), if pts { " · the whole line moves" } else { "" }),
        _ => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_say_the_gain() {
        assert_eq!(drag_words(Some(-3.0), None), "Gain point −3.0 dB");
        assert_eq!(drag_words(None, Some((2.0, true))), "Clip gain +2.0 dB · the whole line moves");
        assert!(hover_words(&Over::Line { gain: 0.0, points: false }).ends_with("double-click: 0 dB"));
    }
    #[test]
    fn line_is_flat_then_straight_then_flat() {
        let gp = [(100.0, 0.0), (200.0, 6.0)];
        assert_eq!(line_db(-3.0, &gp, 0.0), -3.0);
        assert_eq!(line_db(-3.0, &gp, 150.0), 0.0);
        assert_eq!(line_db(-3.0, &gp, 999.0), 3.0);
        assert_eq!(line_db(2.0, &[], 5.0), 2.0);
    }
    #[test]
    fn add_lands_on_the_line_and_tidies() {
        let gp = [(100.0, 0.0), (200.0, 6.0)];
        assert_eq!(added(0.0, &gp, 150.4).unwrap(), vec![(100.0, 0.0), (150.0, 3.0), (200.0, 6.0)]);
        assert_eq!(added(0.0, &gp, 100.0).unwrap(), gp.to_vec()); // one point a frame
        assert!(added(0.0, &vec![(0.0, 0.0); MAX_PTS], 5.0).is_none());
    }
    #[test]
    fn move_stays_between_neighbors() {
        let gp = [(10.0, 0.0), (20.0, 0.0), (30.0, 0.0)];
        assert_eq!(moved(0.0, &gp, 1, 99.0, 5.0, 1000.0)[1], (29.0, 5.0));
        assert_eq!(moved(0.0, &gp, 1, 0.0, -200.0, 1000.0)[1], (11.0, GAIN_MIN));
        assert_eq!(moved(0.0, &gp, 2, 5000.0, 0.0, 1000.0)[2].0, 1000.0);
        assert_eq!(removed(&gp, 0), vec![(20.0, 0.0), (30.0, 0.0)]);
    }
    #[test]
    fn a_moved_point_survives_tidy() {
        let m = moved(0.0, &[(10.0, 0.0)], 0, 10.0, -70.0, 1000.0);
        assert_eq!(tidy(&m)[0].1, -70.0);
        let m = moved(-70.0, &[(10.0, 0.0)], 0, 10.0, 24.0, 1000.0);
        assert_eq!(tidy(&m)[0].1, 94.0);
        let m = moved(24.0, &[(10.0, 0.0)], 0, 10.0, -70.0, 1000.0);
        assert_eq!(tidy(&m)[0].1, -94.0);
    }
    #[test]
    fn sideways_leaves_the_shape_and_the_line_moves_by_displacement() {
        assert_eq!(bend_shape(&project::Shape::Eqp, 0.0, false), project::Shape::Eqp);
        assert!(matches!(bend_shape(&project::Shape::Eqp, -30.0, false), project::Shape::Bend(b) if b > 0.5));
        // A line at +6 dB pressed and not moved up or down stays at +6.
        let y = y_of(0.0, 20.0, 120.0);
        assert_eq!(shifted(6.0, y, y, 20.0, 120.0), 6.0);
        assert!((shifted(6.0, y, y - 10.0, 20.0, 120.0) - 6.0 - 10.0 * 94.0 / 100.0).abs() < 0.1);
    }
    #[test]
    fn scale_round_trips() {
        let y = y_of(-10.0, 20.0, 120.0);
        assert!((db_at(y, 20.0, 120.0) + 10.0).abs() < 1e-3);
    }
    #[test]
    fn diamond_bends() {
        assert_eq!(bend_of(0.0, 0.0, false), project::Shape::Lin);
        assert_eq!(bend_of(0.0, -30.0, false), project::Shape::Bend(0.5));
        assert_eq!(bend_of(0.5, 600.0, false), project::Shape::Bend(-1.0));
        let (_, y) = diamond(0.0, 100.0, &project::Shape::Lin, 0.0, 100.0);
        assert_eq!(y, 50.0);
    }
}
