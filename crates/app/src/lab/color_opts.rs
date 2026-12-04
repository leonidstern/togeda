//! Track color palettes to pick from (Leo 2026-12-02, a pin on the lab's Colors page: "propose different swatches and
//! show them on track waveforms"): each as its ten swatches with the dark label's contrast, then as clips with their
//! waveforms in today's ink. P1 is today's palette (theme::TRACK in project::KEPT's order). Not Apple's system colors
//! (Leo rejected them, CLAUDE.md).
use super::{Lab, say, section, waves::Sound};
use crate::kit::theme;
use gpui::{AnyElement, Context, IntoElement, ParentElement, Styled, Window, div, px};

// ds-ok-next: proposals to pick from, drawn only on this lab page
const PALETTES: [(&str, [u32; 10]); 5] = [
    ("P2 · softer: today's toward grey", [0, 0, 0, 0, 0, 0, 0, 0, 0, 0]),
    ("P3 · pastel: today's toward white", [0, 0, 0, 0, 0, 0, 0, 0, 0, 0]),
    ("P4 · bright and light, as Live's clip colors", [0xff94a6, 0xffa529, 0xcc9927, 0xf7f47c, 0xbffb00, 0x1aff2f, 0x25ffa8, 0x5cffe8, 0x8bc5ff, 0xd86ce4]), // ds-ok: proposals to pick from
    ("P5 · earthy, muted", [0xd9a066, 0xc97b63, 0xc8b04a, 0x9fbe7a, 0x7ab8aa, 0x7fafd0, 0xaa9cd4, 0xd49bc0, 0xe4c493, 0xb3b3b3]), // ds-ok: proposals to pick from
    ("P6 · warm and cool in turn, Leo's four kept first", [0xf18701, 0x7678ed, 0xf7b801, 0x4fb3bf, 0xf35b04, 0x9ad15b, 0xe0709a, 0x5aa9e6, 0xd9b26f, 0xb48ae0]), // ds-ok: proposals to pick from
];

fn lum(c: u32) -> f32 {
    let ch = |v: u32| { let s = v as f32 / 255.0; if s <= 0.03928 { s / 12.92 } else { ((s + 0.055) / 1.055).powf(2.4) } };
    0.2126 * ch((c >> 16) & 255) + 0.7152 * ch((c >> 8) & 255) + 0.0722 * ch(c & 255)
}
fn contrast(a: u32, b: u32) -> f32 { let (x, y) = (lum(a), lum(b)); (x.max(y) + 0.05) / (x.min(y) + 0.05) }
fn mix(a: u32, b: u32, t: f32) -> u32 {
    let ch = |s: u32| (((a >> s) & 255) as f32 * (1.0 - t) + ((b >> s) & 255) as f32 * t).round() as u32;
    (ch(16) << 16) | (ch(8) << 8) | ch(0)
}

fn today() -> [u32; 10] { let mut out = [0u32; 10]; for (i, k) in project::KEPT.iter().enumerate() { out[i] = theme::TRACK[*k as usize]; } out }

fn palette(lab: &mut Lab, label: &str, cols: [u32; 10]) -> AnyElement {
    let low = cols.iter().filter(|c| contrast(**c, theme::PAGE.rgb) < 4.5).count();
    say(lab, format!("Track colors · {label}{}", if low > 0 { format!(" · {low} under 4.5:1 with the dark label") } else { String::new() }));
    let mut sw = div().flex().gap(theme::sp(1.));
    for c in cols {
        let ok = contrast(c, theme::PAGE.rgb) >= 4.5;
        sw = sw.child(div().w(px(theme::H_TRACK * 1.4)).h(px(theme::H_CTL)).flex_none().rounded(px(theme::R2)).bg(theme::c(c)).flex().items_center().justify_center()
            .text_size(px(theme::T_XS)).text_color(theme::c(theme::PAGE)).child(format!("{:.1}{}", contrast(c, theme::PAGE.rgb), if ok { "" } else { " !" })));
    }
    let sounds = [Sound::Drums, Sound::Bass, Sound::Keys, Sound::Vocal, Sound::Pad];
    let names = ["Drums", "Bass", "Keys", "Vocal", "Pad"];
    let mut clips = div().flex().gap(theme::sp(1.));
    for (i, c) in cols.into_iter().enumerate() {
        let s = sounds[i % sounds.len()];
        // The arrangement's own painter (Leo, "dont like how waveform rendered here and text position"), as Waveforms.
        let id = format!("p{i}");
        clips = clips.child(super::waves::draw(super::waves::shown(super::waves::clip(&id, names[i % names.len()], Some(s)), c, Some(s)), theme::H_TRACK * 1.4, theme::H_TRACK - 2.0));
    }
    div().flex().flex_col().gap(theme::sp(1.)).pb(theme::sp(3.)).border_b_1().border_color(theme::c(theme::FILL_2))
        .child(div().text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_2)).child(format!("{label}{}", if low > 0 { format!(" · {low} under 4.5:1 (!)") } else { String::new() })))
        .child(sw).child(clips).into_any_element()
}

pub fn color_options(lab: &mut Lab, _: &mut Window, _: &mut Context<Lab>) -> AnyElement {
    let now = today();
    let mut col = div().flex().flex_col().gap(theme::sp(3.));
    col = col.child(palette(lab, "P1 · now: Leo's palette", now));
    for (label, cols) in PALETTES {
        let cols = match label.as_bytes()[1] { b'2' => now.map(|c| mix(c, theme::RULER_TICK.rgb, 0.3)), b'3' => now.map(|c| mix(c, theme::WHITE.rgb, 0.3)), _ => cols };
        col = col.child(palette(lab, label, cols));
    }
    // P6 in the arrangement's own painter at the timeline's zooms, in a few render variants (Leo: "show real options how
    // it could look with different zooms, different variants of real render").
    let p6 = PALETTES[4].1;
    let variants: [(&str, f32, f32); 5] = [("now: ink 55 % to black, real height", 0.55, 1.0), ("darker ink, 75 %", 0.75, 1.0), ("softer ink, 35 %", 0.35, 1.0),
        ("Waveform Zoom ×2", 0.55, 2.0), ("darker ink and Waveform Zoom ×2", 0.75, 2.0)];
    let mut real = div().flex().flex_col().gap(theme::sp(2.));
    for (k, (label, ink, zoom)) in variants.into_iter().enumerate() {
        say(lab, format!("Track colors · P6 real render · {label}"));
        let mut r = div().flex().items_center().gap(theme::sp(2.))
            .child(div().w(px(theme::H_TRACK * 2.5)).flex_none().text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_2)).child(format!("V{} · {label}", k + 1)));
        for (j, (s, name)) in [(Sound::Drums, "Drums"), (Sound::Vocal, "Vocal")].into_iter().enumerate() {
            let c = p6[[0, 3][j]];
            // Whole project, default zoom, and one beat close up (the clip drawn 8x wider, its second beat shown).
            for (w, scale, off) in [(48.0f32, 1.0f32, 0.0f32), (150.0, 1.0, 0.0), (150.0, 8.0, 150.0)] {
                let id = format!("r{k}{j}{w}{scale}");
                let full = w * scale;
                let el = super::waves::draw_look(super::waves::shown(super::waves::clip(&id, name, Some(s)), c, Some(s)), full, theme::H_TRACK - 2.0, ink, zoom);
                r = r.child(div().relative().overflow_hidden().w(px(w)).h(px(theme::H_TRACK - 2.0)).flex_none()
                    .child(div().absolute().top_0().left(px(-off)).child(el)));
            }
        }
        real = real.child(r);
    }
    div().flex().flex_col()
        .child(section("P6 in the timeline's own render: whole project, default zoom, one beat close up (Drums, Vocal)", real))
        .child(section("Each palette: its ten swatches (the number is the dark label's contrast; ds-check wants 4.5), then clips in those colors", col))
        .into_any_element()
}
