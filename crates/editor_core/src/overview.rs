//! The overview above the ruler (web overview.ts, Live's): the whole project, one thin line per track with its clips,
//! the sections, the loop, the playhead, and a box for what the timeline shows. Drag the box to scroll (it keeps its
//! size), an end of it to zoom, click elsewhere to go there, double-click to fit the project. Beats throughout.

/// The strip's height (web OVERVIEW_H).
pub const H: f32 = 38.0;
/// How near (px) a press must be to the box's ends to drag that end.
pub const EDGE: f32 = 5.0;

/// The beats across the strip: the project's end or the view's, whichever is later, and never less than while the
/// pointer holds it (`held`): a box dragged past the project's end would otherwise shrink the strip under the pointer.
pub fn total(song_end: f64, view_end: f64, held: Option<f64>) -> f64 {
    song_end.max(view_end).max(held.unwrap_or(0.0)).max(1.0)
}

/// What a press in the strip takes hold of.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Grab { Left, Right, Move }

/// The part of the box at `x` (px), the box's ends at `a` and `b` (px): its ends, inside it, or nothing.
pub fn hit(a: f32, b: f32, x: f32) -> Option<Grab> {
    if (x - a).abs() <= EDGE && b - a > 2.0 * EDGE { return Some(Grab::Left); }
    if (x - b).abs() <= EDGE { return Some(Grab::Right); }
    (x > a && x < b).then_some(Grab::Move)
}

/// The view (start, end in beats) after dragging `g` by `dt` beats from `view0`, in a strip `total` beats long. The
/// box keeps its size while moving and stays inside the strip; an end can't cross the other.
pub fn drag(g: Grab, view0: (f64, f64), dt: f64, total: f64) -> (f64, f64) {
    let (s0, e0) = view0;
    let min = total / 2000.0;
    match g {
        Grab::Left => ((s0 + dt).min(e0 - min).max(0.0), e0),
        Grab::Right => (s0, (e0 + dt).max(s0 + min).min(total)),
        Grab::Move => {
            let d = dt.min((total - e0).max(0.0)).max(-s0);
            (s0 + d, e0 + d)
        }
    }
}

/// Where each of `n` tracks draws in a room `room` px tall, as (top offset, height) in px: a line each up to 5 px
/// apart, squeezed to a pixel each, and with more tracks than pixel rows nearby tracks share a row (device pixels at
/// `scale`, so every track still shows).
pub fn rows(n: usize, room: f32, scale: f32) -> Vec<(f32, f32)> {
    if n == 0 { return vec![]; }
    if n as f32 <= room {
        let pitch = (room / n as f32).clamp(1.0, 5.0);
        let line = if pitch >= 3.0 { pitch - 1.0 } else { pitch };
        return (0..n).map(|i| (i as f32 * pitch, line)).collect();
    }
    let dev = (room * scale).floor() as usize;
    (0..n).map(|i| {
        let r0 = i * dev / n;
        let r1 = ((i + 1) * dev / n).max(r0 + 1);
        (r0 as f32 / scale, (r1 - r0) as f32 / scale)
    }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_box_drags_and_its_ends_zoom() {
        assert_eq!(hit(100.0, 200.0, 102.0), Some(Grab::Left));
        assert_eq!(hit(100.0, 200.0, 198.0), Some(Grab::Right));
        assert_eq!(hit(100.0, 200.0, 150.0), Some(Grab::Move));
        assert_eq!(hit(100.0, 200.0, 300.0), None);
        assert_eq!(hit(100.0, 106.0, 101.0), Some(Grab::Right), "a thin box: its right end");
        assert_eq!(drag(Grab::Move, (10.0, 20.0), 5.0, 100.0), (15.0, 25.0));
        assert_eq!(drag(Grab::Move, (10.0, 20.0), 500.0, 100.0), (90.0, 100.0), "stays inside, same size");
        assert_eq!(drag(Grab::Move, (10.0, 20.0), -50.0, 100.0), (0.0, 10.0));
        assert_eq!(drag(Grab::Left, (10.0, 20.0), 4.0, 100.0), (14.0, 20.0));
        assert_eq!(drag(Grab::Left, (10.0, 20.0), 40.0, 100.0), (20.0 - 0.05, 20.0), "can't pass the other end");
        assert_eq!(drag(Grab::Right, (10.0, 20.0), 500.0, 100.0), (10.0, 100.0));
        assert_eq!(total(40.0, 60.0, None), 60.0);
        assert_eq!(total(40.0, 30.0, Some(80.0)), 80.0, "held while the pointer is on it");
    }

    #[test]
    fn tracks_get_lines_then_share_rows() {
        assert_eq!(rows(3, 27.0, 2.0), vec![(0.0, 4.0), (5.0, 4.0), (10.0, 4.0)]);
        let r = rows(20, 27.0, 1.0);
        assert_eq!(r[1], (1.35, 1.35), "a pixel and a bit each, no gap below 3 px");
        let r = rows(100, 27.0, 2.0);
        assert_eq!(r.len(), 100);
        assert!(r.iter().all(|&(_, h)| h >= 0.5), "every track shows");
        assert!(r.last().unwrap().0 < 27.0);
    }
}
