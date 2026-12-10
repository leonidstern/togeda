//! Small pictures in the Inside window's blocks (Leo 2026-12-08, "do recs" on the Inside controls list, pick 3, after
//! Bitwig's Grid): an LFO draws its wave with a dot where it is now, a follower and an envelope their level, a delay
//! its echoes fading by the feedback (six repeats across), saturate its curve with the input's place on it, a filter its response at its
//! cutoff, and a mix how much is dry and how much wet. The shapes come from the file (kind, option); the moving parts
//! from the engine's values now (inside_taps.rs `Now`), drawn only while the project plays.

use crate::kit::theme;
use editor_core::inside_taps::Now;
use gpui::{canvas, div, point, prelude::*, px, size, Bounds, Hsla, PathBuilder, Pixels, Window};

/// A picture's height in its block.
pub const PIC_H: f32 = theme::H_BAR;

/// The kinds that have a picture.
const PICTURED: &[&str] = &["lfo", "follower", "env", "delay", "saturate", "filter", "mix"];

pub fn has(kind: &str) -> bool { PICTURED.contains(&kind) }

/// An LFO's shape at `x` (0..1 of a cycle), −1..1. Random draws held steps (its own, not the engine's).
pub fn wave(shape: &str, x: f32) -> f32 {
    let x = x.rem_euclid(1.0);
    match shape {
        "tri" => if x < 0.25 { 4.0 * x } else if x < 0.75 { 2.0 - 4.0 * x } else { 4.0 * x - 4.0 },
        "saw" => 2.0 * x - 1.0,
        "square" => if x < 0.5 { 1.0 } else { -1.0 },
        "random" => [0.6, -0.3, 0.9, -0.8, 0.1, -0.5, 0.4, -0.1][(x * 8.0) as usize % 8],
        _ => (x * std::f32::consts::TAU).sin(),
    }
}

/// Where on the cycle an LFO is, from its value now and the one before (rising or falling): the nearest point of
/// its shape with that value and that slope.
pub fn wave_at(shape: &str, v: f32, was: Option<f32>) -> f32 {
    let rising = was.is_none_or(|w| v >= w);
    let n = 128;
    let mut best = (f32::MAX, 0.0);
    for i in 0..n {
        let x = i as f32 / n as f32;
        let (a, b) = (wave(shape, x), wave(shape, x + 1.0 / n as f32));
        if (b >= a) != rising && shape != "square" && shape != "random" { continue; }
        let d = (a - v).abs();
        if d < best.0 { best = (d, x); }
    }
    best.1
}

/// Saturate's curve: what an input of `x` comes out as with `drive` dB, scaled so full scale stays full scale.
pub fn saturate(kind: &str, x: f32, drive: f32) -> f32 {
    let g = 10f32.powf(drive / 20.0);
    let f = |x: f32| match kind {
        "hard" => x.clamp(-1.0, 1.0),
        "tube" => (x + 0.2 * x * x).tanh(),
        _ => x.tanh(),
    };
    let top = f(g).abs().max(f(-g).abs()).max(1e-6);
    f(x * g) / top
}

/// A filter's gain at `f` Hz (linear, a second-order response) for its type, cutoff, Q and dB.
pub fn response(kind: &str, f: f32, cutoff: f32, q: f32, db: f32) -> f32 {
    let w = f / cutoff.max(1.0);
    let q = q.max(0.1);
    let den = ((1.0 - w * w).powi(2) + (w / q).powi(2)).sqrt().max(1e-6);
    let a = 10f32.powf(db / 40.0);
    match kind {
        "hp" => w * w / den,
        "bp" => (w / q) / den,
        "notch" => (1.0 - w * w).abs() / den,
        "peak" => { let bump = (w / q) / den; 1.0 + (a * a - 1.0) * bump }
        "lowshelf" => { let s = 1.0 / (1.0 + w * w); 1.0 + (a * a - 1.0) * s }
        "highshelf" => { let s = w * w / (1.0 + w * w); 1.0 + (a * a - 1.0) * s }
        _ => 1.0 / den,
    }
}

/// An input's value now, by its name in the kind's order.
fn input(kind: &str, now: Option<&Now>, name: &str) -> Option<f32> {
    let j = super::model::input_names(kind).iter().position(|n| *n == name)?;
    now?.ins.get(j).copied().flatten()
}

/// A number in an option's words: "2000 ms" → 2000.
fn number_in(s: &str) -> Option<f32> { s.split_whitespace().find_map(|w| w.parse().ok()) }

fn stroke(window: &mut Window, pts: &[(f32, f32)], b: Bounds<Pixels>, col: Hsla) {
    if pts.len() < 2 { return; }
    let mut pb = PathBuilder::stroke(px(theme::LINE_W * 1.5)); // ds-ok: a picture's curve, as pictures draw it
    let at = |p: (f32, f32)| point(b.left() + px(p.0), b.top() + px(p.1));
    pb.move_to(at(pts[0]));
    for p in &pts[1..] { pb.line_to(at(*p)); }
    if let Ok(p) = pb.build() { window.paint_path(p, col); }
}

fn dot(window: &mut Window, b: Bounds<Pixels>, x: f32, y: f32, col: Hsla) {
    let r = theme::SPACE_INLINE * 1.5;
    window.paint_quad(gpui::fill(Bounds::new(point(b.left() + px(x - r), b.top() + px(y - r)), size(px(r * 2.0), px(r * 2.0))), col).corner_radii(px(r)));
}

fn bar(window: &mut Window, b: Bounds<Pixels>, y: f32, h: f32, part: f32, col: Hsla) {
    let w = f32::from(b.size.width) * part.clamp(0.0, 1.0);
    window.paint_quad(gpui::fill(Bounds::new(point(b.left(), b.top() + px(y)), size(px(w), px(h))), col));
}

/// A level 0..1 on a dB scale from −60 dBFS (bars).
fn db_part(v: f32) -> f32 { if v <= 1e-4 { 0.0 } else { ((20.0 * v.log10() + 60.0) / 60.0).clamp(0.0, 1.0) } }

/// A block's picture: None for a kind with none. `live`: the project plays, so its moving parts show.
pub fn picture(kind: &str, option: &str, now: Option<Now>, live: bool) -> Option<gpui::AnyElement> {
    if !has(kind) { return None; }
    let (kind, option) = (kind.to_string(), option.to_string());
    let now = now.filter(|_| live);
    let shape_col = theme::c(if live { theme::FG_2 } else { theme::FG_3 });
    let move_col = theme::c(theme::LEVEL);
    if kind == "mix" {
        // Two bars with their words, so the words aren't drawn on a canvas.
        let (dry, wet) = (input(&kind, now.as_ref(), "dry").map(f32::abs), input(&kind, now.as_ref(), "wet").map(f32::abs));
        let row = |name: &'static str, v: Option<f32>| div().flex().items_center().gap(px(theme::SPACE_TIGHT)).h(px(theme::H_CTL_XS))
            .child(div().flex_none().w(px(theme::P_KNOB)).text_size(px(theme::T_MICRO)).text_color(theme::c(theme::FG_3)).child(name))
            .child(div().flex_1().h(px(theme::SPACE_TIGHT)).rounded(px(theme::R1)).bg(theme::c(theme::SUNK)).child(canvas(|_, _, _| (), move |b, _, window, _| {
                if let Some(v) = v { bar(window, b, 0.0, f32::from(b.size.height), db_part(v), theme::c(theme::LEVEL)); }
            }).size_full()));
        return Some(div().h(px(PIC_H)).flex().flex_col().justify_center().child(row("Dry", dry)).child(row("Wet", wet)).into_any_element());
    }
    Some(div().h(px(PIC_H)).py(px(theme::SPACE_INLINE)).child(div().size_full().rounded(px(theme::R1)).bg(theme::c(theme::SUNK)).child(canvas(|_, _, _| (), move |b, _, window, _| {
        let (w, h) = (f32::from(b.size.width), f32::from(b.size.height));
        let pad = theme::SPACE_TIGHT;
        let y_of = |v: f32| h / 2.0 - v.clamp(-1.0, 1.0) * (h / 2.0 - pad);
        let up_of = |v: f32| h - pad - v.clamp(0.0, 1.0) * (h - 2.0 * pad);
        let steps = 96;
        match kind.as_str() {
            "lfo" => {
                let shape = if option.is_empty() { "sine" } else { option.as_str() };
                let pts: Vec<(f32, f32)> = (0..=steps).map(|i| { let x = i as f32 / steps as f32; (x * w, y_of(wave(shape, x))) }).collect();
                stroke(window, &pts, b, shape_col);
                if let Some(v) = now.as_ref().and_then(|n| n.out) {
                    let x = wave_at(shape, v, now.as_ref().and_then(|n| n.was));
                    dot(window, b, x * w, y_of(v), move_col);
                }
            }
            "follower" => {
                // A meter across the middle, 0..1 as the follower gives it.
                let v = now.as_ref().and_then(|n| n.out).unwrap_or(0.0);
                bar(window, b, h / 2.0 - pad / 2.0, pad, 1.0, theme::c(theme::FILL_3));
                bar(window, b, h / 2.0 - pad / 2.0, pad, v, move_col);
            }
            "env" => {
                let get = |n: &str, d: f32| input(&kind, now.as_ref(), n).unwrap_or(d);
                let (a, d, s, r) = (get("attack", 10.0).max(0.0), get("decay", 100.0).max(0.0), get("sustain", 0.7).clamp(0.0, 1.0), get("release", 200.0).max(0.0));
                let hold = (a + d + r).max(1.0) * 0.5;
                let total = (a + d + hold + r).max(1.0);
                let x = |t: f32| t / total * w;
                let pts = [(0.0, up_of(0.0)), (x(a), up_of(1.0)), (x(a + d), up_of(s)), (x(a + d + hold), up_of(s)), (w, up_of(0.0))];
                stroke(window, &pts, b, shape_col);
                if let Some(v) = now.as_ref().and_then(|n| n.out) { bar(window, b, up_of(v), theme::LINE_W, 1.0, move_col); }
            }
            "delay" => {
                let max = number_in(&option).unwrap_or(1000.0).max(1.0);
                let time = input(&kind, now.as_ref(), "time").unwrap_or(max / 4.0).clamp(1.0, max);
                let fb = input(&kind, now.as_ref(), "feedback").unwrap_or(0.0).abs().min(0.99);
                // Six repeats across, so the echoes fading by the feedback show whatever the time.
                let max = time * 6.0;
                // The dry hit at the left, then a tap every `time`, each as tall as the feedback leaves it.
                let mut level = 1.0f32;
                let mut t = 0.0;
                while t <= max {
                    let x = t / max * (w - pad * 2.0) + pad;
                    let col = if t == 0.0 { shape_col } else { move_col };
                    window.paint_quad(gpui::fill(Bounds::new(point(b.left() + px(x), b.top() + px(up_of(level))), size(px(theme::LINE_W * 2.0), px(up_of(0.0) - up_of(level)))), col));
                    t += time;
                    level = if t == time { 1.0 } else { level * fb };
                    if level < 0.02 { break; }
                }
            }
            "saturate" => {
                let ty = if option.is_empty() { "soft" } else { option.as_str() };
                let drive = input(&kind, now.as_ref(), "drive").unwrap_or(6.0);
                let x_of = |x: f32| w / 2.0 + x * (w / 2.0 - pad);
                let pts: Vec<(f32, f32)> = (0..=steps).map(|i| { let x = i as f32 / steps as f32 * 2.0 - 1.0; (x_of(x), y_of(saturate(ty, x, drive))) }).collect();
                stroke(window, &pts, b, shape_col);
                if let Some(v) = input(&kind, now.as_ref(), "input") { let v = v.clamp(-1.0, 1.0); dot(window, b, x_of(v), y_of(saturate(ty, v, drive)), move_col); }
            }
            "filter" => {
                let ty = if option.is_empty() { "lp" } else { option.as_str() };
                let get = |n: &str, d: f32| input(&kind, now.as_ref(), n).unwrap_or(d);
                let (cut, q, db) = (get("cutoff", 1000.0), get("q", 0.707), get("db", 0.0));
                // 20 Hz to 20 kHz across, −24 to +12 dB up.
                let f_of = |x: f32| 20.0 * 1000f32.powf(x);
                let y_db = |g: f32| { let d = (20.0 * g.max(1e-6).log10()).clamp(-24.0, 12.0); pad + (12.0 - d) / 36.0 * (h - 2.0 * pad) };
                let pts: Vec<(f32, f32)> = (0..=steps).map(|i| { let x = i as f32 / steps as f32; (x * w, y_db(response(ty, f_of(x), cut, q, db))) }).collect();
                stroke(window, &pts, b, if now.is_some() { move_col } else { shape_col });
            }
            _ => {}
        }
    }).size_full())).into_any_element())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_lfos_dot_finds_its_place_by_value_and_slope() {
        let up = wave_at("sine", 0.5, Some(0.4));
        let down = wave_at("sine", 0.5, Some(0.6));
        assert!((wave("sine", up) - 0.5).abs() < 0.06 && up < 0.25, "rising through 0.5 is early in the cycle");
        assert!((wave("sine", down) - 0.5).abs() < 0.06 && down > 0.25 && down < 0.5, "falling through 0.5 is after the top");
        assert!((wave_at("saw", 0.0, None) - 0.5).abs() < 0.02);
    }

    #[test]
    fn saturate_keeps_full_scale_and_bends_more_with_drive() {
        for ty in ["soft", "hard", "tube"] { assert!((saturate(ty, 1.0, 12.0).abs() - 1.0).abs() < 0.05, "{ty} keeps full scale"); }
        assert!(saturate("soft", 0.3, 18.0) > saturate("soft", 0.3, 0.0), "more drive lifts the quiet part");
    }

    #[test]
    fn a_low_pass_passes_lows_and_cuts_highs() {
        assert!((response("lp", 20.0, 1000.0, 0.707, 0.0) - 1.0).abs() < 0.01);
        assert!(response("lp", 10_000.0, 1000.0, 0.707, 0.0) < 0.02);
        assert!(response("hp", 20.0, 1000.0, 0.707, 0.0) < 0.01);
        assert!(response("peak", 1000.0, 1000.0, 1.0, 12.0) > 3.0);
    }

    #[test]
    fn only_the_kinds_with_a_picture_get_one() {
        assert!(has("lfo") && has("delay") && has("mix"));
        assert!(!has("gain") && !has("pan"));
    }
}
