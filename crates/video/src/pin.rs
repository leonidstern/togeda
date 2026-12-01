//! A comment's pin drawn on a still (Leo 2026-11-29, pins on the picture), for `togeda comments --frames`: the same
//! marks togeda-picture's `--pin` draws with Core Graphics, in plain Rust so it is tested everywhere. A box for a
//! region, else a ring with a thin white ring outside it, in Togeda's accent; positions are parts of the frame from
//! its top left. `fit` first scales a frame down the way AVAssetImageGenerator's `maximumSize` (1280) does.
use crate::Frame;

/// Togeda's accent (0.04, 0.52, 1.0).
pub const ACCENT: [u8; 3] = [10, 133, 255];
const WHITE: [u8; 3] = [255, 255, 255];

/// The frame scaled down (area average) so neither side is over `max`, aspect kept; unchanged when it fits.
pub fn fit(f: &Frame, max: u32) -> Frame {
    let (w, h) = (f.width, f.height);
    if w == 0 || h == 0 || (w <= max && h <= max) {
        return f.clone();
    }
    let k = (max as f64 / w as f64).min(max as f64 / h as f64);
    let (nw, nh) = (((w as f64 * k).round() as u32).max(1), ((h as f64 * k).round() as u32).max(1));
    let mut out = vec![0u8; nw as usize * nh as usize * 4];
    let (sx, sy) = (w as f64 / nw as f64, h as f64 / nh as f64);
    for y in 0..nh {
        let (y0, y1) = ((y as f64 * sy) as u32, (((y + 1) as f64 * sy).ceil() as u32).min(h));
        for x in 0..nw {
            let (x0, x1) = ((x as f64 * sx) as u32, (((x + 1) as f64 * sx).ceil() as u32).min(w));
            let mut sum = [0u32; 4];
            for yy in y0..y1 {
                let row = yy as usize * w as usize;
                for xx in x0..x1 {
                    let i = (row + xx as usize) * 4;
                    for (c, s) in sum.iter_mut().enumerate() {
                        *s += f.rgba[i + c] as u32;
                    }
                }
            }
            let n = ((y1 - y0) * (x1 - x0)).max(1);
            let o = (y as usize * nw as usize + x as usize) * 4;
            for c in 0..4 {
                out[o + c] = ((sum[c] + n / 2) / n) as u8;
            }
        }
    }
    Frame { index: f.index, width: nw, height: nh, rgba: out }
}

/// Paints `color` over pixels whose distance to an outline (from `dist`) is within half of `lw`, antialiased, only
/// inside the box (x0, y0)-(x1, y1) in pixels.
fn stroke(f: &mut Frame, bounds: (f64, f64, f64, f64), lw: f64, color: [u8; 3], dist: impl Fn(f64, f64) -> f64) {
    let (w, h) = (f.width as i64, f.height as i64);
    let pad = lw + 2.0;
    let (x0, y0) = (((bounds.0 - pad).floor() as i64).max(0), ((bounds.1 - pad).floor() as i64).max(0));
    let (x1, y1) = (((bounds.2 + pad).ceil() as i64).min(w), ((bounds.3 + pad).ceil() as i64).min(h));
    for y in y0..y1 {
        for x in x0..x1 {
            let d = dist(x as f64 + 0.5, y as f64 + 0.5).abs();
            let a = (lw / 2.0 + 0.5 - d).clamp(0.0, 1.0);
            if a <= 0.0 {
                continue;
            }
            let i = (y as usize * f.width as usize + x as usize) * 4;
            for c in 0..3 {
                let v = f.rgba[i + c] as f64;
                f.rgba[i + c] = (v + (color[c] as f64 - v) * a).round() as u8;
            }
            f.rgba[i + 3] = 255;
        }
    }
}

/// Draws a comment's pin: a box at (x, y) of size (w, h) when either is over 0, else a ring centered on (x, y).
/// All are parts of the frame, from the top left (as the comment's `spot`).
pub fn draw(f: &mut Frame, x: f64, y: f64, w: f64, h: f64) {
    let (fw, fh) = (f.width as f64, f.height as f64);
    if fw == 0.0 || fh == 0.0 {
        return;
    }
    let (px, py, lw) = (x * fw, y * fh, (fw / 400.0).max(2.0));
    if w > 0.0 || h > 0.0 {
        let (bx1, by1) = (px + (w * fw).max(1.0), py + (h * fh).max(1.0));
        // Distance to the rectangle's outline: inside, to the nearest side; outside, to the nearest point on it.
        let dist = |qx: f64, qy: f64| {
            let (ox, oy) = ((px - qx).max(qx - bx1).max(0.0), (py - qy).max(qy - by1).max(0.0));
            if ox > 0.0 || oy > 0.0 { (ox * ox + oy * oy).sqrt() } else { (qx - px).min(bx1 - qx).min(qy - py).min(by1 - qy) }
        };
        stroke(f, (px, py, bx1, by1), lw, ACCENT, dist);
    } else {
        let r = (fw / 60.0).max(8.0);
        let ring = |rr: f64| move |qx: f64, qy: f64| ((qx - px).powi(2) + (qy - py).powi(2)).sqrt() - rr;
        let b = r + 2.0 * lw;
        stroke(f, (px - b, py - b, px + b, py + b), lw, ACCENT, ring(r));
        stroke(f, (px - b, py - b, px + b, py + b), lw / 2.0, WHITE, ring(r + lw));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grey(w: u32, h: u32) -> Frame {
        Frame { index: 0, width: w, height: h, rgba: [40u8, 40, 40, 255].repeat((w * h) as usize) }
    }
    fn px(f: &Frame, x: u32, y: u32) -> [u8; 3] {
        let i = (y * f.width + x) as usize * 4;
        [f.rgba[i], f.rgba[i + 1], f.rgba[i + 2]]
    }

    #[test]
    fn ring_around_a_point() {
        let mut f = grey(1200, 600);
        draw(&mut f, 0.5, 0.5, 0.0, 0.0);
        // r = 1200 / 60 = 20, lw = 3: the accent at 20 px from the center, the white ring at 23, the middle untouched.
        // (pixel centers sit at +0.5, so x 619 is 19.5 px out and x 622 is 22.5 px: on each ring's line)
        assert_eq!(px(&f, 619, 300), ACCENT);
        assert_eq!(px(&f, 600, 280), ACCENT);
        // The white ring is 1.5 px wide, so no pixel is fully on it: mostly white, grey (equal channels).
        let w = px(&f, 622, 300);
        assert!(w[0] > 180 && w[0] == w[1] && w[1] == w[2], "{w:?}");
        assert_eq!(px(&f, 600, 300), [40, 40, 40]);
        assert_eq!(px(&f, 10, 10), [40, 40, 40]);
    }

    #[test]
    fn box_for_a_region() {
        let mut f = grey(800, 400);
        draw(&mut f, 0.25, 0.25, 0.5, 0.5);
        // The box is (200, 100) to (600, 300); lw = 2.
        assert_eq!(px(&f, 200, 200), ACCENT);
        assert_eq!(px(&f, 599, 150), ACCENT);
        assert_eq!(px(&f, 400, 100), ACCENT);
        assert_eq!(px(&f, 400, 200), [40, 40, 40]);
        assert_eq!(px(&f, 100, 50), [40, 40, 40]);
    }

    #[test]
    fn pin_at_the_edge_stays_inside_the_frame() {
        let mut f = grey(100, 50);
        draw(&mut f, 1.0, 1.0, 0.0, 0.0);
        draw(&mut f, 0.0, 0.0, 2.0, 2.0);
        assert_eq!(f.rgba.len(), 100 * 50 * 4);
    }

    #[test]
    fn fit_scales_down_keeping_aspect() {
        let f = grey(3840, 2160);
        let s = fit(&f, 1280);
        assert_eq!((s.width, s.height), (1280, 720));
        assert_eq!(px(&s, 640, 360), [40, 40, 40]);
        let small = grey(640, 360);
        assert_eq!((fit(&small, 1280).width, fit(&small, 1280).height), (640, 360));
        let tall = grey(1080, 1920);
        assert_eq!((fit(&tall, 1280).width, fit(&tall, 1280).height), (720, 1280));
    }
}
