//! The displays of instrument and MIDI cards (Leo 2026-12-04, picks 14 to 19 on the card variants): a big synth's tab
//! brings its own (the keyboard on Macros, the filter curve on Filter, the envelope on Amp, the wave on Osc), drawn
//! from the knobs on that tab, curves in the track's color on the page as every picture is.
use super::looks::CardLook;
use super::*;
use editor_core::look as lk;
use editor_core::picture::{self as pic, Picture};

/// The words a synth display is named by in a look (`lk::synth_word`).
pub fn is_synth_word(w: &str) -> bool { matches!(w, "keys" | "filter" | "env" | "osc" | "voices" | "seq" | "arp" | "motion") }

/// A step sequencer's lanes (pick 16), as its tabs name them.
pub const LANES: [&str; 4] = ["Notes", "Velocity", "Chance", "Length"];

/// The rows a note grid spans (pick 16): the steps' lowest to highest pitch, at least an octave, centered.
pub fn grid_rows(pitches: &[f64]) -> (i64, i64) {
    let lo = pitches.iter().fold(f64::MAX, |a, &b| a.min(b)).round() as i64;
    let hi = pitches.iter().fold(f64::MIN, |a, &b| a.max(b)).round() as i64;
    if pitches.is_empty() { return (60, 72); }
    let span = (hi - lo).max(12);
    let lo = lo - (span - (hi - lo)) / 2;
    (lo, lo + span)
}

/// What a modulator's motion looks like (pick 18), from the block its first output reads: an LFO's wave by its shape,
/// a follower's duck (a quick drop on each beat, a slow way back), else a sine.
#[derive(Clone, Debug, PartialEq)]
pub enum Motion { Wave(String), Duck }

/// The motion's height at `x` (0..1 the width, two beats or cycles across), -1..1.
pub fn motion_at(m: &Motion, x: f32) -> f32 {
    match m {
        Motion::Wave(shape) => wave_named(shape, x * 2.0),
        Motion::Duck => { let t = (x * 2.0).fract(); 1.0 - 2.0 * (-t * 5.0).exp() }
    }
}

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
            "seq" => {
                let Some(d) = self.device_file(s, cx) else { return div().into_any_element() };
                let steps = d.seq_steps(&|id| s.params.get(id).copied()).unwrap_or_default();
                let lane = self.seq_lane.get(&s.key).copied().unwrap_or(0).min(LANES.len() - 1);
                let playing = self.step_shown.or_else(|| {
                    let tr = self.mix.as_ref().map(|m| m.read(cx).transport.clone()).filter(|tr| tr.playing)?;
                    let b = d.blocks.iter().find(|b| b.kind == "seq")?;
                    let rate = b.inputs.iter().find(|(n, _)| n == "rate").map_or(0.25, |(_, a)| lk::eval_expr(a, &|_| 0.0)).max(1.0f64 / 64.0);
                    let beat = tr.pos / (self.doc.read(cx).edit.song().rate * 0.5);
                    Some(((beat / rate).floor() as i64).rem_euclid(steps.len().max(1) as i64) as usize)
                });
                let mut tabs = div().flex_none().h(px(theme::H_CTL_SM)).flex().gap(px(theme::LINE_W)).p(px(theme::LINE_W)).rounded(px(theme::R1)).bg(theme::c(theme::FILL_1));
                for (j, nm) in LANES.iter().enumerate() {
                    let (key, lit) = (s.key.clone(), j == lane);
                    tabs = tabs.child(crate::info::tip(div().id(SharedString::from(format!("fx-lane-{}-{j}", s.key))), format!("Show each step's {}", nm.to_lowercase()))
                        .role(gpui::Role::Tab).aria_label(*nm).aria_selected(lit)
                        .flex_1().min_w_0().h_full().flex().items_center().justify_center().rounded(px(theme::R1)).whitespace_nowrap().overflow_hidden()
                        .when(lit, |d| d.bg(theme::c(theme::FILL_4))).text_size(px(theme::T_MICRO)).text_color(theme::c(if lit { theme::WHITE } else { theme::FG_2 }))
                        .child(*nm)
                        .on_mouse_down(gpui::MouseButton::Left, cx.listener(move |p, _: &gpui::MouseDownEvent, _, cx| { cx.stop_propagation(); p.seq_lane.insert(key.clone(), j); cx.notify(); })));
                }
                let n = steps.len();
                let words = format!("{n} steps{}", playing.map_or(String::new(), |k| format!(", step {} playing", k + 1)));
                let grid = gpui::canvas(|_, _, _| (), move |b, _, window, _| {
                    let (x0, y0, w, h) = (f32::from(b.origin.x), f32::from(b.origin.y), f32::from(b.size.width), f32::from(b.size.height));
                    window.paint_quad(gpui::fill(b, theme::c(theme::PAGE)));
                    if n == 0 { return; }
                    let cw = w / n as f32;
                    let rect = |x: f32, y: f32, w: f32, h: f32| gpui::Bounds::new(gpui::point(px(x), px(y)), gpui::size(px(w), px(h)));
                    // The playing step is a lighter column, never blue; beats are lined.
                    if let Some(k) = playing { window.paint_quad(gpui::fill(rect(x0 + k as f32 * cw, y0, cw, h), theme::c(theme::FILL_2))); }
                    for k in (4..n).step_by(4) { window.paint_quad(gpui::fill(rect(x0 + k as f32 * cw, y0, theme::LINE_W, h), theme::c(theme::LINE_GRID_WELL))); }
                    let ink = |st: &lk::SeqStep| if st.chance >= 1.0 { tcol } else { theme::c(theme::FG_3) };
                    let pad = 2.0; // ds-ok: a cell's inset in the grid
                    if lane == 0 {
                        let (lo, hi) = grid_rows(&steps.iter().map(|x| x.pitch).collect::<Vec<_>>());
                        let rh = h / (hi - lo + 1) as f32;
                        for (k, st) in steps.iter().enumerate() {
                            if st.chance <= 0.0 { continue; }
                            let row = (hi - st.pitch.round() as i64) as f32;
                            let len = if st.length > 0.0 { st.length as f32 } else { 1.0 };
                            window.paint_quad(gpui::fill(rect(x0 + k as f32 * cw + pad / 2.0, y0 + row * rh, (len * cw - pad).max(1.0), rh.max(2.0)), ink(st)));
                        }
                    } else {
                        let top = steps.iter().map(|x| x.length.max(1.0)).fold(1.0f64, f64::max);
                        for (k, st) in steps.iter().enumerate() {
                            let v = match lane { 1 => st.velocity, 2 => st.chance, _ => st.length.max(1.0) / top } as f32;
                            let bh = (h - pad * 2.0) * v.clamp(0.0, 1.0);
                            window.paint_quad(gpui::fill(rect(x0 + k as f32 * cw + pad, y0 + h - pad - bh, (cw - pad * 2.0).max(1.0), bh), if lane == 2 { ink(st) } else { tcol }));
                        }
                    }
                }).size_full();
                div().size_full().p(inner).flex().flex_col().gap(theme::sp(0.5)).child(tabs)
                    .child(crate::info::tip(div().id(SharedString::from(format!("fx-seq-{}", s.key))), words).role(gpui::Role::Image).aria_label("The steps")
                        .flex_1().min_h_0().rounded(px(theme::R1)).overflow_hidden().child(grid)).into_any_element()
            }
            "arp" => {
                let order = self.device_file(s, cx).and_then(|d| d.arp_order().map(str::to_string)).unwrap_or_default();
                let held = self.held_of(t, cx);
                let mut seg = div().flex_none().h(px(theme::H_CTL_SM)).flex().gap(px(theme::LINE_W)).p(px(theme::LINE_W)).rounded(px(theme::R1)).bg(theme::c(theme::FILL_1));
                for o in lk::ARP_ORDERS {
                    let lit = *o == order;
                    let word = match *o { "updown" => "Up/Down".to_string(), w => format!("{}{}", w[..1].to_uppercase(), &w[1..]) };
                    seg = seg.child(div().flex_1().min_w_0().h_full().flex().items_center().justify_center().rounded(px(theme::R1)).whitespace_nowrap().overflow_hidden()
                        .when(lit, |d| d.bg(theme::c(theme::FILL_4))).text_size(px(theme::T_MICRO)).text_color(theme::c(if lit { theme::WHITE } else { theme::FG_2 })).child(word));
                }
                let names = if held.is_empty() { "No notes held".to_string() } else { held.iter().map(|p| editor_core::roll::layout::note_name(*p)).collect::<Vec<_>>().join(" ") };
                div().size_full().p(inner).flex().flex_col().gap(theme::sp(1.))
                    .child(crate::info::tip(div().id(SharedString::from(format!("fx-arp-order-{}", s.key))), format!("Order: {order} (its file sets it: Change with Claude to change it)")).role(gpui::Role::Image).aria_label(SharedString::from(format!("Order {order}"))).child(seg))
                    .child(div().flex_1().flex().items_center().justify_center().text_size(px(theme::T_BASE)).font_weight(gpui::FontWeight::MEDIUM)
                        .text_color(theme::c(if held.is_empty() { theme::FG_3 } else { theme::FG })).child(names))
                    .child(div().flex_none().h(px(theme::H_CTL)).rounded(px(theme::R1)).overflow_hidden().child(card::key_strip(held, tcol))).into_any_element()
            }
            "motion" => {
                let d = self.device_file(s, cx);
                let motion = d.as_ref().and_then(|d| {
                    let (_, a) = d.mods.first()?;
                    let mut names = vec![];
                    lk::expr_names(a, &mut names);
                    let b = d.blocks.iter().find(|b| names.contains(&b.name))?;
                    Some(match b.kind.as_str() { "lfo" => Motion::Wave(if b.option.is_empty() { "sine".into() } else { b.option.clone() }), "follower" => Motion::Duck, _ => Motion::Wave("sine".into()) })
                }).unwrap_or(Motion::Wave("sine".into()));
                // The targets named, read-only: "→ Omnisphere · Level" (a line each; Map sets them).
                let targets: Vec<String> = project::edit::mod_maps(s).iter().filter_map(|m| {
                    let to = t.fx.iter().find(|x| x.key == m.slot)?;
                    let pname = to.info.as_ref().and_then(|v| v.as_array()).and_then(|a| a.iter().find(|p| p["id"].as_str() == Some(m.param.as_str()))).and_then(|p| p["name"].as_str()).unwrap_or(&m.param).to_string();
                    Some(format!("→ {} · {pname}", shown_name(to)))
                }).collect();
                let lines: Vec<gpui::AnyElement> = if targets.is_empty() {
                    vec![div().text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_3)).child("→ Map, then click a knob").into_any_element()]
                } else {
                    targets.into_iter().map(|w| div().text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_2)).whitespace_nowrap().overflow_hidden().child(w).into_any_element()).collect()
                };
                let wave = gpui::canvas(|_, _, _| (), move |b, _, window, _| {
                    window.paint_quad(gpui::fill(b, theme::c(theme::PAGE)));
                    let pad = 6.0;
                    let (x0, w) = (f32::from(b.origin.x) + pad, f32::from(b.size.width) - pad * 2.0);
                    let (mid, amp) = (f32::from(b.origin.y) + f32::from(b.size.height) / 2.0, f32::from(b.size.height) / 2.0 - pad);
                    let mut pb = gpui::PathBuilder::stroke(px(theme::LINE_W * 1.5)); // ds-ok: a picture's curve, as pictures draw it
                    let n = 128;
                    for k in 0..=n {
                        let x = k as f32 / n as f32;
                        let p = gpui::point(px(x0 + x * w), px(mid - motion_at(&motion, x) * amp));
                        if k == 0 { pb.move_to(p) } else { pb.line_to(p) }
                    }
                    if let Ok(p) = pb.build() { window.paint_path(p, tcol); }
                }).size_full();
                div().size_full().p(inner).flex().flex_col().gap(theme::sp(1.))
                    .child(crate::info::tip(div().id(SharedString::from(format!("fx-motion-{}", s.key))), "How it moves what it's mapped to").role(gpui::Role::Image).aria_label("Its motion")
                        .flex_1().min_h_0().rounded(px(theme::R1)).overflow_hidden().child(wave))
                    .child(div().flex_none().flex().flex_col().gap(theme::sp(0.5)).children(lines)).into_any_element()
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
        assert!(is_synth_word("env") && is_synth_word("seq") && !is_synth_word("eq"));
        assert_eq!(grid_rows(&[36.0, 39.0, 43.0]), (34, 46), "an octave at least, centered");
        assert_eq!(grid_rows(&[24.0, 48.0]), (24, 48));
        // A duck drops at each beat and comes back slowly; an LFO's motion is its wave.
        assert!(motion_at(&Motion::Duck, 0.0) < -0.99 && motion_at(&Motion::Duck, 0.45) > 0.9);
        assert_eq!(motion_at(&Motion::Wave("square".into()), 0.1), 1.0);
        assert_eq!((wave_named("square", 0.25), wave_named("square", 0.75)), (1.0, -1.0));
        assert!((wave_named("tri", 0.25) - 1.0).abs() < 1e-5 && (wave_named("tri", 0.75) + 1.0).abs() < 1e-5);
    }
}
