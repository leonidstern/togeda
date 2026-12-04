//! The arrangement's canvas to pick from (Leo 2026-12-02, on the MIDI clips part: "now i dont like our canvas, can u
//! propose ideas/colors"): the lanes, their lines and the grid behind the same clips. C1 is today's.
use super::{Lab, say, section, waves::{Algo, Sound, clip, mix_col, paint_algo, paint_real}};
use crate::kit::theme;
use gpui::{AnyElement, App, BorderStyle, Bounds, Context, Corners, Edges, Hsla, IntoElement, ParentElement, Pixels, Styled, Window, canvas, div, fill, point, px, quad, size, transparent_black};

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
            Look::Alternate if i % 2 == 1 => theme::c(theme::FILL_2_SOLID),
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
    let contrast = contrast_options(lab);
    div().flex().flex_col()
        .child(section("Canvas and clip contrast: canvas, grid, clip edge and waveform ink together (the earthy palette)", contrast))
        .child(section("The arrangement's canvas behind the same clips", col)).into_any_element()
}

// ---------- Canvas and clip contrast (Leo 2026-12-02, on the empty grid beside clips: "propose grid color that matches
// our colors in contrast", then "need that track/wave colors fits and be nicely contrasted against grid and wave
// itself, outline options"). Four tracks of real clips (the arrangement's painter) in the earthy palette over the
// canvas, zebra and grid as app/draw.rs draws them; each option changes canvas, grid, clip edge and ink together.
// CC1 is today's.

#[derive(Clone, Copy, PartialEq)]
enum Grid { Black(f32, f32), White(f32, f32), Warm(f32, f32), Tinted(f32, f32) }
#[derive(Clone, Copy, PartialEq)]
enum Edge { None, ClipDarker, Dark }
#[derive(Clone, Copy)]
struct Contrast { canvas: u32, grid: Grid, edge: Edge, ink: f32 }

/// `a` toward `b` by `t`, as a plain 0xRRGGBB (for the contrast numbers).
fn mix_rgb(a: u32, b: u32, t: f32) -> u32 {
    let ch = |s: u32| (((a >> s) & 255) as f32 * (1.0 - t) + ((b >> s) & 255) as f32 * t).round() as u32;
    ch(16) << 16 | ch(8) << 8 | ch(0)
}

/// WCAG's relative luminance and contrast ratio.
fn lum(c: u32) -> f32 {
    let f = |s: u32| { let v = ((c >> s) & 255) as f32 / 255.0; if v <= 0.03928 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) } }; // ds-ok: sRGB to linear
    0.2126 * f(16) + 0.7152 * f(8) + 0.0722 * f(0) // ds-ok: WCAG's weights
}
fn ratio(a: u32, b: u32) -> f32 { let (x, y) = (lum(a), lum(b)); (x.max(y) + 0.05) / (x.min(y) + 0.05) } // ds-ok: WCAG's flare

/// The four tracks' colors: the first four kept slots, as new tracks take them.
fn colors() -> [u32; 4] { std::array::from_fn(|k| theme::TRACK[project::KEPT[k] as usize]) }

/// "clip/canvas 2.1–3.4 · wave/clip 3.9–5.2", the lowest and highest of the four colors.
fn numbers(o: Contrast) -> String {
    let span = |v: [f32; 4]| (v.iter().cloned().fold(f32::MAX, f32::min), v.iter().cloned().fold(0.0, f32::max));
    let (a, b) = span(colors().map(|c| ratio(c, o.canvas)));
    let (p, q) = span(colors().map(|c| ratio(mix_rgb(c, theme::EDGE.rgb, o.ink), c)));
    format!("clip / canvas {a:.1}–{b:.1} : 1 · wave / clip {p:.1}–{q:.1} : 1")
}

fn paint_contrast(o: Contrast, b: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
    let (x0, y0, w, h) = (f32::from(b.origin.x), f32::from(b.origin.y), f32::from(b.size.width), f32::from(b.size.height));
    let lanes: [(Sound, &str, [f32; 2]); 4] = [(Sound::Drums, "Drums", [0.0, 4.0]), (Sound::Bass, "Bass", [2.0, 6.0]), (Sound::Keys, "Keys", [1.0, 5.0]), (Sound::Vocal, "Vocal", [0.5, 4.5])]; // ds-ok: where each track's two clips start, in bars
    let cols = colors();
    let lh = h / 4.0; // ds-ok: four tracks
    let bars = 8.0; // ds-ok: eight bars across
    let bar = w / bars;
    window.paint_quad(fill(b, theme::c(o.canvas)));
    // Zebra, as the arrangement: every other bar white 3 %.
    for k in (1..bars as usize).step_by(2) { window.paint_quad(fill(r(x0 + k as f32 * bar, y0, bar, h), theme::ca(theme::WHITE, 0.03))); } // ds-ok: the app's zebra
    // Grid: bars and beats, one device pixel wide.
    let hair = 1.0 / window.scale_factor();
    for k in 0..(bars as usize * 4) { // ds-ok: four beats a bar
        let x = x0 + k as f32 * bar / 4.0; // ds-ok: four beats a bar
        let on_bar = k % 4 == 0; // ds-ok: four beats a bar
        for (i, c) in cols.iter().enumerate() {
            let ink = match o.grid {
                Grid::Black(a, z) => theme::ca(theme::EDGE, if on_bar { a } else { z }),
                Grid::White(a, z) => theme::ca(theme::WHITE, if on_bar { a } else { z }),
                Grid::Warm(a, z) => Hsla { a: if on_bar { a } else { z }, ..mix_col(theme::EDGE.rgb, theme::TRACK[project::KEPT[0] as usize], 0.35) }, // ds-ok: black a third toward the palette's ochre
                Grid::Tinted(a, z) => Hsla { a: if on_bar { a } else { z }, ..theme::c(*c) },
            };
            window.paint_quad(fill(r(x, y0 + i as f32 * lh, hair, lh), ink));
        }
    }
    for (i, ((s, name, starts), color)) in lanes.iter().zip(cols).enumerate() {
        let y = y0 + i as f32 * lh;
        window.paint_quad(fill(r(x0, y + lh - 1.0, w, 1.0), theme::c(theme::EDGE))); // the line under each track, as now
        for (n, at) in starts.iter().enumerate() {
            let (cx0, cw) = (x0 + at * bar, bar * 2.0); // ds-ok: 8 beats, two bars
            let cb = r(cx0, y + 1.0, cw, lh - 2.0); // as draw_all: a pixel above and below
            paint_real(&clip(&format!("cc{i}{n}"), name, Some(*s)), color, *s, o.ink, cb, window, cx);
            let edge = match o.edge {
                Edge::None => None,
                Edge::ClipDarker => Some(mix_col(color, theme::EDGE.rgb, 0.4)), // ds-ok: the clip's color 40 % to black
                Edge::Dark => Some(theme::ca(theme::EDGE, 0.7)), // ds-ok: black at 70 %
            };
            if let Some(e) = edge {
                let eb = r(cx0 + 1.0, y + 1.0, cw - 1.0, lh - 2.0); // the clip's body: it starts a pixel in
                window.paint_quad(quad(eb, Corners::all(px(theme::R2)), transparent_black(), Edges::all(px(theme::LINE_W)), e, BorderStyle::default()));
            }
        }
    }
}

fn contrast_options(lab: &mut Lab) -> AnyElement {
    let now = theme::FILL_2_TWICE_SOLID.rgb;
    let warm = mix_rgb(now, theme::TRACK[project::KEPT[0] as usize], 0.08); // ds-ok: today's grey 8 % toward the ochre
    let opts = [
        (Contrast { canvas: now, grid: Grid::Black(0.15, 0.06), edge: Edge::None, ink: 0.75 }, // ds-ok: today's values
            "CC1 · now: light grey, black grid 15 / 6 %, no edge, ink 75 %"),
        (Contrast { canvas: theme::FILL_2_SOLID.rgb, grid: Grid::White(0.06, 0.03), edge: Edge::None, ink: 0.75 }, // ds-ok: a faint light grid on the darker grey
            "CC2 · darker grey, white grid 6 / 3 %, no edge, ink 75 %"),
        (Contrast { canvas: theme::FILL_2_SOLID.rgb, grid: Grid::White(0.06, 0.03), edge: Edge::ClipDarker, ink: 0.85 }, // ds-ok: the proposal's values
            "CC3 · darker grey, white grid, 1 px edge of the clip's color darker, ink 85 % (rec)"),
        (Contrast { canvas: warm, grid: Grid::Warm(0.3, 0.12), edge: Edge::ClipDarker, ink: 0.75 }, // ds-ok: the proposal's values
            "CC4 · warm grey, warm brown grid 30 / 12 %, 1 px darker clip edge, ink 75 %"),
        (Contrast { canvas: theme::FILL_3_SOLID.rgb, grid: Grid::Black(0.2, 0.08), edge: Edge::Dark, ink: 0.85 }, // ds-ok: the proposal's values
            "CC5 · lighter grey, black grid 20 / 8 %, 1 px dark edge, ink 85 %"),
        (Contrast { canvas: theme::PAGE.rgb, grid: Grid::Tinted(0.1, 0.04), edge: Edge::None, ink: 0.65 }, // ds-ok: the proposal's values
            "CC6 · the page's dark grey, grid in each track's color 10 / 4 %, no edge, ink 65 %"),
    ];
    let mut col = div().flex().flex_col();
    for (o, label) in opts {
        let nums = numbers(o);
        say(lab, format!("Canvas options · Contrast · {label} · {nums}"));
        col = col.child(div().flex().items_center().gap(theme::sp(3.)).border_b_1().border_color(theme::c(theme::FILL_2)).py(theme::sp(1.))
            .child(div().w(px(theme::H_TRACK * 3.0)).flex_none().flex().flex_col().gap(theme::sp(1.))
                .child(div().text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_2)).child(label))
                .child(div().text_size(px(theme::T_MICRO)).text_color(theme::c(theme::FG_3)).child(nums)))
            .child(canvas(|_, _, _| (), move |b, _, window, cx| paint_contrast(o, b, window, cx)).w(px(theme::H_TRACK * 14.0)).h(px(theme::H_TRACK * 4.0)).flex_none()));
    }
    col.into_any_element()
}
