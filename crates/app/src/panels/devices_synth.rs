//! The displays of instrument and MIDI cards (Leo 2026-12-04, picks 14 to 19 on the card variants): a big synth's tab
//! brings its own (the keyboard on Macros, the filter curve on Filter, the envelope on Amp, the wave on Osc), drawn
//! from the knobs on that tab, curves in the track's color on the page as every picture is.
use super::looks::CardLook;
use super::*;
use editor_core::look as lk;
use editor_core::picture::{self as pic, Picture};

/// The words a synth display is named by in a look (`lk::synth_word`).
pub fn is_synth_word(w: &str) -> bool { matches!(w, "keys" | "filter" | "env" | "osc" | "voices") }

/// The envelope's corners on a box `w` × `h` (0, 0 top left), from attack, decay, sustain and release as 0..1: each
/// time part at least a sliver, the sustain held a fixed quarter.
pub fn env_points(a: f32, d: f32, s: f32, r: f32, w: f32, h: f32) -> [(f32, f32); 5] {
    let (a, d, r) = (a.max(0.04), d.max(0.04), r.max(0.04));
    let hold = 0.25;
    let k = w / (a + d + hold + r);
    let (xa, xd) = (a * k, (a + d) * k);
    let xs = xd + hold * k;
    let y = |v: f32| h - v.clamp(0.0, 1.0) * h;
    [(0.0, h), (xa, 0.0), (xd, y(s)), (xs, y(s)), (w, h)]
}

/// A device oscillator's wave at phase `x` by its shape's name (pick 15): sine, tri, saw or square.
pub fn wave_named(shape: &str, x: f32) -> f32 {
    let x = x.rem_euclid(1.0);
    match shape {
        "sine" => (x * std::f32::consts::TAU).sin(),
        "tri" => 1.0 - 4.0 * ((x + 0.25).rem_euclid(1.0) - 0.5).abs(),
        "square" => if x < 0.5 { 1.0 } else { -1.0 },
        _ => wave_at(1.0, x),
    }
}

/// The wave's height at phase `x` (0..1 a cycle), from a shape knob's position: a sine at 0 to a saw at 1.
pub fn wave_at(shape: f32, x: f32) -> f32 {
    let sine = (x * std::f32::consts::TAU).sin();
    let saw = 1.0 - 2.0 * (x + 0.5).fract();
    (1.0 - shape) * sine + shape * saw
}

impl DevicePanel {
    /// A synth tab's display (pick 14), from the knobs on its page.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn synth_display(&mut self, t: &Track, s: &FxSlot, all: &[KnobView], cl: &CardLook, slot: &lk::Placed, page: usize, h: f32, cx: &mut Context<Self>) -> gpui::AnyElement {
        let word = slot.picture.as_deref().unwrap_or_default();
        let slots: &[lk::Placed] = cl.r.pages.get(page).map_or(&cl.r.slots, |pg| &pg.slots);
        let on_page: Vec<KnobView> = slots.iter().filter_map(|p| p.param.and_then(|i| all.get(i)).cloned()).collect();
        let find = |keys: &[&str]| on_page.iter().find(|k| { let n = k.name.to_lowercase(); keys.iter().any(|w| n.contains(w)) }).cloned();
        let tcol = theme::c(project::PALETTE[t.color.rem_euclid(project::PALETTE.len() as i64) as usize]);
        let inner = theme::sp(0.5);
        let boxed = |c: gpui::AnyElement| div().size_full().p(inner).child(div().relative().size_full().rounded(px(theme::R1)).overflow_hidden().bg(theme::c(theme::PAGE)).child(c)).into_any_element();
        match word {
            "filter" => {
                let (cut, res) = (find(&["cut", "freq"]), find(&["res", "reso"]));
                let f = cut.as_ref().and_then(|k| pic::parse(&k.text, "").filter(|(_, u)| u == "hz").map(|x| x.0)).unwrap_or_else(|| 20.0 * 1000f64.powf(cut.as_ref().map_or(0.6, |k| k.v as f64)));
                let q = 0.7 + res.as_ref().map_or(0.2, |k| k.v as f64) * 6.0;
                let pc = Picture::Filter { f, q, ty: pic::FilterType::Lp, slope: 24.0, knobs: vec![] };
                div().size_full().p(inner).child(self.picture_box(t, s, &pc, None, h - f32::from(inner) * 2.0, cx)).into_any_element()
            }
            "keys" => {
                let held = self.held_of(t, cx);
                let words = if held.is_empty() { "Keyboard: the notes it plays light here".to_string() } else { format!("Keyboard: {} held", held.iter().map(|p| editor_core::roll::layout::note_name(*p)).collect::<Vec<_>>().join(", ")) };
                // The notes by name above a keyboard one control high: what it plays, readable and seen.
                let names = if held.is_empty() { "No notes".to_string() } else { held.iter().map(|p| editor_core::roll::layout::note_name(*p)).collect::<Vec<_>>().join(" ") };
                boxed(crate::info::tip(div().id(SharedString::from(format!("fx-synth-keys-{}", s.key))), words).role(gpui::Role::Image).aria_label("Notes held now")
                    .size_full().flex().flex_col().justify_end().gap(theme::sp(1.)).p(theme::sp(1.))
                    .child(div().flex_1().flex().items_center().justify_center().text_size(px(theme::T_BASE)).font_weight(gpui::FontWeight::MEDIUM)
                        .text_color(theme::c(if held.is_empty() { theme::FG_3 } else { theme::FG })).child(names))
                    .child(div().flex_none().h(px(theme::H_CTL)).rounded(px(theme::R1)).overflow_hidden().child(card::key_strip(held, tcol))).into_any_element())
            }
            "env" => {
                let v = |keys: &[&str], or: f32| find(keys).map_or(or, |k| k.v);
                let (a, d, su, r) = (v(&["att"], 0.1), v(&["dec"], 0.3), v(&["sus"], 0.7), v(&["rel"], 0.4));
                boxed(gpui::canvas(|_, _, _| (), move |b, _, window, _| {
                    let pad = 6.0;
                    let (x0, y0) = (f32::from(b.origin.x) + pad, f32::from(b.origin.y) + pad);
                    let pts = env_points(a, d, su, r, f32::from(b.size.width) - pad * 2.0, f32::from(b.size.height) - pad * 2.0);
                    let mut pb = gpui::PathBuilder::stroke(px(theme::LINE_W * 1.5)); // ds-ok: a picture's curve, as pictures draw it
                    for (k, (x, y)) in pts.iter().enumerate() { let p = gpui::point(px(x0 + x), px(y0 + y)); if k == 0 { pb.move_to(p) } else { pb.line_to(p) } }
                    if let Ok(p) = pb.build() { window.paint_path(p, tcol); }
                }).absolute().inset_0().into_any_element())
            }
            "voices" => {
                // Pick 15: how many notes it plays at once, a number as the meters' values are.
                let n = slot.text.clone().unwrap_or_default();
                div().size_full().p(inner).child(crate::info::tip(div().id(SharedString::from(format!("fx-voices-{}", s.key))), format!("{n} voices: notes it plays at once"))
                    .size_full().flex().flex_col().items_center().justify_center()
                    .child(div().text_size(px(theme::T_MICRO)).text_color(theme::c(theme::FG_2)).child("Voices"))
                    .child(div().text_size(px(theme::T_BASE)).font_weight(gpui::FontWeight::MEDIUM).text_color(theme::c(theme::WHITE)).child(n))).into_any_element()
            }
            _ => {
                let named = slot.text.clone();
                let shape = find(&["shape", "wave", "morph", "type"]).map_or(0.5, |k| k.v);
                boxed(gpui::canvas(|_, _, _| (), move |b, _, window, _| {
                    let pad = 6.0;
                    let (x0, w) = (f32::from(b.origin.x) + pad, f32::from(b.size.width) - pad * 2.0);
                    let (mid, amp) = (f32::from(b.origin.y) + f32::from(b.size.height) / 2.0, f32::from(b.size.height) / 2.0 - pad);
                    let mut pb = gpui::PathBuilder::stroke(px(theme::LINE_W * 1.5)); // ds-ok: a picture's curve, as pictures draw it
                    let n = 96;
                    for k in 0..=n {
                        let x = k as f32 / n as f32;
                        let y = match &named { Some(nm) => wave_named(nm, x * 2.0), None => wave_at(shape, (x * 2.0).fract()) };
                        let p = gpui::point(px(x0 + x * w), px(mid - y * amp));
                        if k == 0 { pb.move_to(p) } else { pb.line_to(p) }
                    }
                    if let Ok(p) = pb.build() { window.paint_path(p, tcol); }
                }).absolute().inset_0().into_any_element())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_envelope_rises_falls_to_sustain_holds_and_releases_to_the_floor() {
        let p = env_points(0.2, 0.2, 0.5, 0.2, 100.0, 50.0);
        assert_eq!((p[0], p[4]), ((0.0, 50.0), (100.0, 50.0)));
        assert_eq!(p[1].1, 0.0);
        assert_eq!((p[2].1, p[3].1), (25.0, 25.0));
        assert!(p.windows(2).all(|w| w[0].0 <= w[1].0));
    }

    #[test]
    fn the_wave_goes_from_sine_to_saw_with_its_shape() {
        assert!((wave_at(0.0, 0.25) - 1.0).abs() < 1e-5);
        assert!((wave_at(1.0, 0.0) - 0.0).abs() < 1e-5 && wave_at(1.0, 0.49) < -0.9);
        assert!(is_synth_word("env") && !is_synth_word("eq"));
        assert_eq!((wave_named("square", 0.25), wave_named("square", 0.75)), (1.0, -1.0));
        assert!((wave_named("tri", 0.25) - 1.0).abs() < 1e-5 && (wave_named("tri", 0.75) + 1.0).abs() < 1e-5);
    }
}
