//! Clip selection options (Leo 2026-12-02, "show section with options how to select clips"): ways to draw a selected
//! clip in the arrangement. Each row is an audio track and a MIDI track over the arrangement's canvas (light grey,
//! zebra bars, debossed lines), the clips selected on the left and the same clips not selected on the right, drawn by
//! the arrangement's own painter (`app::paint_lab_clip`, app/draw.rs). S1 is today's.
use super::{Lab, say, section, waves::{Sound, clip, peaks}};
use crate::kit::theme;
use editor_core::edit::{NAME_H, fade_handle_y};
use gpui::{AnyElement, App, BorderStyle, Bounds, Context, Corners, Edges, Hsla, IntoElement, ParentElement, Pixels, Styled, TextAlign, TextRun, Window, canvas, div, fill, point, px, quad, size, transparent_black};
use project::{Clip, Shape};

#[derive(Clone, Copy, PartialEq)]
enum Sel { Now, Lighter, NameBar, White, TopBar, FadeOthers, MidiHandles, Live }

const BARS: f32 = 8.0; // ds-ok: eight bars across
const AT: [f32; 2] = [1.0, 5.0]; // ds-ok: the selected clips start at bar 2, the same clips not selected at bar 6
const LEN_BARS: f32 = 2.0; // ds-ok: an eight-beat clip, two bars
const INK: f32 = 0.75; // ds-ok: today's waveform ink

fn r(x: f32, y: f32, w: f32, h: f32) -> Bounds<Pixels> { Bounds::new(point(px(x), px(y)), size(px(w), px(h))) }

/// A clip's top corners round, its bottom square (a bar along the top).
fn top_corners() -> Corners<Pixels> { Corners { top_left: px(theme::R2), top_right: px(theme::R2), ..Corners::default() } }

/// `a` toward `b` by `t`, as a 0xRRGGBB (a track color made lighter).
fn toward(a: u32, b: u32, t: f32) -> u32 {
    let ch = |s: u32| (((a >> s) & 255) as f32 * (1.0 - t) + ((b >> s) & 255) as f32 * t).round() as u32;
    ch(16) << 16 | ch(8) << 8 | ch(0)
}

fn track(k: usize) -> u32 { theme::TRACK[project::KEPT[k % project::KEPT.len()] as usize] }

fn audio_clip(id: &str) -> Clip {
    let mut c = clip(id, "Vocal", Some(Sound::Vocal));
    c.fades = Some(([0.5, 0.5], [Shape::Lin, Shape::Lin])); // ds-ok: half-beat fades, so the handles sit inside the clip
    c
}

fn midi_clip(id: &str) -> Clip {
    let mut c = clip(id, "Keys", None);
    // ds-ok-next: a made-up two-chord figure over eight beats: (pitch, start beat, length)
    c.notes = vec![(60, 0.0, 1.5), (64, 0.0, 1.5), (67, 0.0, 1.5), (72, 2.0, 0.5), (71, 2.5, 0.5), (67, 3.0, 1.0), (57, 4.0, 1.5), (60, 4.0, 1.5), (64, 4.0, 1.5), (69, 6.0, 0.5), (67, 6.5, 0.5), (64, 7.0, 1.0)];
    c.vel = vec![100; c.notes.len()]; // ds-ok: one velocity
    c
}

fn text_w(window: &mut Window, s: &str, sz: f32) -> f32 {
    let run = TextRun { len: s.len(), font: theme::ui_font(), color: theme::c(theme::FG), background_color: None, underline: None, strikethrough: None };
    f32::from(window.text_system().shape_line(s.to_string().into(), px(sz), &[run], None).width)
}

fn text(window: &mut Window, cx: &mut App, s: &str, x: f32, y: f32, ink: Hsla) {
    let run = TextRun { len: s.len(), font: theme::ui_font(), color: ink, background_color: None, underline: None, strikethrough: None };
    let line = window.text_system().shape_line(s.to_string().into(), px(theme::T_MICRO), &[run], None);
    line.paint(point(px(x), px(y)), px(theme::T_MICRO + 4.0), TextAlign::Left, None, window, cx).ok(); // ds-ok: as draw.rs's text
}

/// The name bar painted over in `bar`, the name (and an audio clip's ∞) in `ink`, placed as draw.rs places them.
fn name_bar(window: &mut Window, cx: &mut App, (x, y, w): (f32, f32, f32), name: &str, audio: bool, bar: Hsla, ink: Hsla) {
    let top = top_corners();
    window.paint_quad(quad(r(x, y, w, NAME_H), top, bar, Edges::default(), transparent_black(), BorderStyle::default()));
    text(window, cx, name, x + 4.0, y + 2.0, ink); // ds-ok: draw.rs's name inset
    if audio {
        let lw = text_w(window, "∞", theme::T_MICRO);
        text(window, cx, "∞", x + w - lw - 4.0, y + 2.0, ink); // ds-ok: draw.rs's loop mark inset
    }
}

/// draw.rs's `outline`: a 1.5 px frame.
fn frame(window: &mut Window, (x, y, w, h): (f32, f32, f32, f32), c: Hsla) {
    let t = 1.5; // ds-ok: draw.rs's selected MIDI outline
    for b in [r(x, y, w, t), r(x, y + h - t, w, t), r(x, y, t, h), r(x + w - t, y, t, h)] { window.paint_quad(fill(b, c)); }
}

/// draw.rs's fade handle (Live's lime square with a dark edge) centred on (x, y).
fn handle(window: &mut Window, x: f32, y: f32) {
    window.paint_quad(fill(r(x - 4.0, y - 4.0, 8.0, 8.0), theme::c(theme::EDGE))); // ds-ok: draw.rs's 8 px handle edge
    window.paint_quad(fill(r(x - 3.0, y - 3.0, 6.0, 6.0), theme::c(theme::FADE_HANDLE))); // ds-ok: draw.rs's 6 px handle
}

fn paint(o: Sel, b: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
    let (x0, y0, w, h) = (f32::from(b.origin.x), f32::from(b.origin.y), f32::from(b.size.width), f32::from(b.size.height));
    let lh = h / 2.0; // ds-ok: two tracks
    let bar = w / BARS;
    let hair = 1.0 / window.scale_factor();
    // The canvas as draw.rs: light grey, every other bar white 3 %, debossed bar lines, faint beats, debossed track lines.
    window.paint_quad(fill(b, theme::c(theme::FILL_2_TWICE_SOLID)));
    for k in (1..BARS as usize).step_by(2) { window.paint_quad(fill(r(x0 + k as f32 * bar, y0, bar, h), theme::ca(theme::WHITE, 0.03))); } // ds-ok: the app's zebra
    for k in 0..(BARS as usize * 4) { // ds-ok: four beats a bar
        let x = x0 + k as f32 * bar / 4.0; // ds-ok: four beats a bar
        if k % 4 == 0 { // ds-ok: four beats a bar
            window.paint_quad(fill(r(x, y0, hair, h), theme::ca(theme::EDGE, 0.3))); // ds-ok: draw.rs's debossed bar line
            window.paint_quad(fill(r(x + hair, y0, hair, h), theme::ca(theme::WHITE, 0.06))); // ds-ok: draw.rs's debossed bar line
        } else {
            window.paint_quad(fill(r(x, y0, hair, h), theme::ca(theme::EDGE, 0.06))); // ds-ok: draw.rs's beat line
        }
    }
    for i in 0..2 {
        let y = y0 + (i + 1) as f32 * lh;
        window.paint_quad(fill(r(x0, y - 2.0 * hair, w, hair), theme::ca(theme::EDGE, 0.5))); // ds-ok: draw.rs's line between tracks
        window.paint_quad(fill(r(x0, y - hair, w, hair), theme::ca(theme::WHITE, 0.06))); // ds-ok: draw.rs's line between tracks
    }
    for (i, midi) in [false, true].into_iter().enumerate() {
        let y = y0 + i as f32 * lh;
        let color = track(i);
        for (n, at) in AT.iter().enumerate() {
            let on = n == 0;
            let c = if midi { midi_clip(&format!("sel-m{n}")) } else { audio_clip(&format!("sel-a{n}")) };
            let (ax, aw) = (x0 + at * bar, bar * LEN_BARS);
            let shade = match o {
                Sel::Lighter if on => toward(color, theme::WHITE.rgb, 0.25), // ds-ok: a step toward white
                Sel::Live if on => toward(color, theme::WHITE.rgb, 0.35), // ds-ok: Live's lighter body
                _ => color,
            };
            // Audio clips keep their fade handles when selected in every option (they are how a fade is pulled).
            let handles = on && !midi;
            let cb = r(ax, y + 1.0, aw, lh - 2.0); // as draw_all: a pixel above and below
            crate::app::with_lab_look(INK, 1.0, || crate::app::paint_lab_clip(&c, shade, midi, (!midi).then(|| peaks(Sound::Vocal)), false, false, handles, cb, window, cx));
            // The body as the painter draws it: a pixel in from the clip's start.
            let body = (ax + 1.0, y + 1.0, aw - 1.0, lh - 2.0);
            if !on {
                if o == Sel::FadeOthers {
                    let veil = Hsla { a: 0.45, ..theme::c(theme::FILL_2_TWICE_SOLID) }; // ds-ok: the canvas over it at 45 %
                    window.paint_quad(quad(r(body.0, body.1, body.2, body.3), Corners::all(px(theme::R2)), veil, Edges::default(), transparent_black(), BorderStyle::default()));
                }
                continue;
            }
            match o {
                Sel::Now | Sel::FadeOthers => if midi { frame(window, body, theme::c(theme::ACCENT)); },
                Sel::Lighter => {}
                Sel::NameBar => name_bar(window, cx, (body.0, body.1, body.2), &c.name, !midi, theme::c(theme::PAGE), theme::c(color)),
                Sel::White => window.paint_quad(quad(r(body.0, body.1, body.2, body.3), Corners::all(px(theme::R2)), transparent_black(), Edges::all(px(theme::LINE_W)), theme::c(theme::WHITE), BorderStyle::default())),
                Sel::TopBar => {
                    let top = top_corners();
                    window.paint_quad(quad(r(body.0, body.1, body.2, 2.0), top, theme::c(theme::ACCENT), Edges::default(), transparent_black(), BorderStyle::default())); // ds-ok: the 2 px bar
                }
                Sel::MidiHandles => if midi {
                    let hy = y + 1.0 + fade_handle_y(NAME_H) - 1.0; // as paint_fades: on the body's top edge
                    handle(window, ax, hy);
                    handle(window, ax + aw, hy);
                },
                Sel::Live => name_bar(window, cx, (body.0, body.1, body.2), &c.name, !midi, theme::c(theme::ACCENT), theme::c(theme::WHITE)),
            }
            // The audio clip's fade handles back on top of a repainted name bar, where paint_fades put them.
            if !midi && matches!(o, Sel::NameBar | Sel::Live) && let Some((len, _)) = &c.fades {
                let (ppb, hy) = (aw / (LEN_BARS * 4.0), y + 1.0 + fade_handle_y(NAME_H) - 1.0); // ds-ok: four beats a bar
                handle(window, ax + len[0] as f32 * ppb, hy);
                handle(window, ax + aw - len[1] as f32 * ppb, hy);
            }
        }
    }
}

pub fn select_options(lab: &mut Lab, _: &mut Window, _: &mut Context<Lab>) -> AnyElement {
    let opts = [
        (Sel::Now, "S1 · now: an audio clip shows its fade handles, a MIDI clip a 1.5 px accent outline"),
        (Sel::Lighter, "S2 · the selected clip a step lighter (its color 25 % toward white)"),
        (Sel::NameBar, "S3 · the name bar inverted: dark, the name in the clip's color"),
        (Sel::White, "S4 · a 1 px white outline round the clip"),
        (Sel::TopBar, "S5 · a 2 px accent bar along the top edge, on audio and MIDI alike (rec)"),
        (Sel::FadeOthers, "S6 · S1, and clips not selected fade back while any clip is selected"),
        (Sel::MidiHandles, "S7 · the same lime handles on MIDI clips too, no outline"),
        (Sel::Live, "S8 · Live's look: the body tinted lighter, the name bar in the accent"),
    ];
    let cw = theme::H_TRACK * 14.0; // ds-ok: the canvas, as the other options pages
    let lw = theme::H_TRACK * 3.0; // ds-ok: the label column, as the other options pages
    let bar = cw / BARS;
    let cap = |s: &str, at: f32| div().absolute().left(px(at * bar)).text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_3)).child(s.to_string());
    let head = div().flex().gap(theme::sp(3.)).pb(theme::sp(1.))
        .child(div().w(px(lw)).flex_none())
        .child(div().relative().w(px(cw)).h(px(theme::H_CTL_SM)).flex_none().child(cap("Selected", AT[0])).child(cap("Not selected", AT[1])));
    let mut col = div().flex().flex_col().child(head);
    for (o, label) in opts {
        say(lab, format!("Clip selection options · {label} · Vocal (audio) and Keys (MIDI), selected and not"));
        col = col.child(div().flex().items_center().gap(theme::sp(3.)).border_b_1().border_color(theme::c(theme::FILL_2)).py(theme::sp(1.))
            .child(div().w(px(lw)).flex_none().text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_2)).child(label))
            .child(canvas(|_, _, _| (), move |b, _, window, cx| paint(o, b, window, cx)).w(px(cw)).h(px(theme::H_TRACK * 2.0)).flex_none()));
    }
    div().flex().flex_col()
        .child(section("A selected clip, audio (Vocal) above MIDI (Keys): selected on the left, the same clips not selected on the right. Blue means on or selected.", col))
        .into_any_element()
}
