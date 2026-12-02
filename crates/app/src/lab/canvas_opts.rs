//! The arrangement's canvas to pick from (Leo 2026-12-02, on the MIDI clips part: "now i dont like our canvas, can u
//! propose ideas/colors"): the lanes, their lines and the grid behind the same clips. C1 is today's.
use super::{Lab, say, section, waves::{Algo, Sound, mix_col, paint_algo}};
use crate::kit::theme;
use gpui::{AnyElement, Bounds, Context, IntoElement, ParentElement, Pixels, Styled, Window, canvas, div, fill, point, px, size};

#[derive(Clone, Copy)]
enum Look { Now, Alternate, Tinted, Darker, BarShade, Lighter, Gaps }

fn r(x: f32, y: f32, w: f32, h: f32) -> Bounds<Pixels> { Bounds::new(point(px(x), px(y)), size(px(w), px(h))) }

fn paint(look: Look, b: Bounds<Pixels>, window: &mut Window) {
    let (x0, y0, w, h) = (f32::from(b.origin.x), f32::from(b.origin.y), f32::from(b.size.width), f32::from(b.size.height));
    let track = |k: usize| theme::TRACK[project::KEPT[k % project::KEPT.len()] as usize];
    let lanes: [(Sound, usize, f32, f32); 4] = [(Sound::Drums, 0, 0.0, 1.0), (Sound::Bass, 1, 0.25, 1.0), (Sound::Keys, 2, 0.0, 0.75), (Sound::Vocal, 3, 0.25, 0.9)];
    let lh = h / 4.0;
    let bar = w / 16.0;
    let base = match look { Look::Darker => mix_col(theme::PAGE.rgb, theme::EDGE.rgb, 0.45), Look::Lighter => theme::c(theme::FILL_2_TWICE_SOLID), _ => theme::c(theme::PAGE) };
    window.paint_quad(fill(b, if matches!(look, Look::Gaps) { theme::c(theme::EDGE) } else { base }));
    for (i, (_, k, _, _)) in lanes.iter().enumerate() {
        let y = y0 + i as f32 * lh;
        let (ly, lhh) = if matches!(look, Look::Gaps) { (y + 1.0, lh - 2.0) } else { (y, lh) };
        let lane = match look {
            Look::Alternate if i % 2 == 1 => theme::c(theme::FILL_1_SOLID),
            Look::Tinted => mix_col(theme::PAGE.rgb, track(*k), 0.07),
            Look::Gaps => base,
            _ => base,
        };
        window.paint_quad(fill(r(x0, ly, w, lhh), lane));
    }
    // Bar shading: every other bar a step lighter (Bitwig).
    if matches!(look, Look::BarShade) {
        for k in (1..16).step_by(2) { window.paint_quad(fill(r(x0 + k as f32 * bar, y0, bar, h), theme::ca(theme::WHITE, 0.025))); }
    }
    // Grid: bars, then beats fainter.
    let (bar_ink, beat_ink) = match look {
        Look::Darker => (theme::ca(theme::WHITE, 0.07), theme::ca(theme::WHITE, 0.03)),
        Look::Lighter => (theme::ca(theme::EDGE, 0.25), theme::ca(theme::EDGE, 0.1)),
        _ => (theme::c(theme::FILL_2_SOLID), theme::ca(theme::WHITE, 0.03)),
    };
    for k in 0..64 {
        let x = (x0 + k as f32 * bar / 4.0).round();
        window.paint_quad(fill(r(x, y0, 1.0, h), if k % 4 == 0 { bar_ink } else { beat_ink }));
    }
    for (i, (s, k, a, z)) in lanes.iter().enumerate() {
        let y = y0 + i as f32 * lh;
        if !matches!(look, Look::Gaps) && i > 0 { window.paint_quad(fill(r(x0, y, w, 1.0), theme::c(theme::EDGE))); }
        let (cx0, cx1) = (x0 + a * w, x0 + z * w);
        paint_algo(*s, track(*k), Algo::Envelope, (0.0, 1.0), r(cx0, y + 1.0, cx1 - cx0, lh - 2.0), window);
    }
}

pub fn canvas_options(lab: &mut Lab, _: &mut Window, _: &mut Context<Lab>) -> AnyElement {
    let looks = [
        (Look::Now, "C1 · now: the page's grey, bar lines, a black line between tracks"),
        (Look::Alternate, "C2 · every other track a step lighter"),
        (Look::Tinted, "C3 · each track's lane tinted with its color"),
        (Look::Darker, "C4 · a darker canvas, softer grid"),
        (Look::BarShade, "C5 · every other bar a step lighter (Bitwig)"),
        (Look::Lighter, "C6 · a lighter grey canvas (Logic)"),
        (Look::Gaps, "C7 · tracks as rows with a gap between, no lines"),
    ];
    let mut col = div().flex().flex_col();
    for (look, label) in looks {
        say(lab, format!("Canvas options · {label}"));
        col = col.child(div().flex().items_center().gap(theme::sp(3.)).border_b_1().border_color(theme::c(theme::FILL_2)).py(theme::sp(1.))
            .child(div().w(px(theme::H_TRACK * 3.0)).flex_none().text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_2)).child(label))
            .child(canvas(|_, _, _| (), move |b, _, window, _| paint(look, b, window)).w(px(theme::H_TRACK * 14.0)).h(px(theme::H_TRACK * 3.0)).flex_none()));
    }
    div().flex().flex_col().child(section("The arrangement's canvas behind the same clips", col)).into_any_element()
}
