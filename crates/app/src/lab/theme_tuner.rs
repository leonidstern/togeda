//! The lab's Theme tuner page (Leo 2026-12-04, "lets do 1,2" on quick theme testing): the tuner's controls
//! (panels::theme_tuner, the same as Togeda Settings › Theme) with a name and Save as Theme, then every kept track
//! color on a clip and a track head, audio clips, and the WCAG contrast of the theme in use, low ones marked. Every move
//! writes the custom theme (kit::theme_live), so the lab and a running app redraw in it. Save as Theme puts the seeds
//! into design/tokens.json `themes` (tokens.mjs `--save`), which a build then ships.
use super::{Lab, say, section, waves};
use crate::kit::{Push, Tone, theme, theme::Col, theme_live};
use crate::panels::theme_tuner::{self as tt, SEEDS, Tunes, Tuner};
use gpui::{AnyElement, Context, FontWeight, Hsla, IntoElement, ParentElement, Styled, Window, div, prelude::FluentBuilder, px};

impl Tunes for Lab {
    fn tuner(&self) -> &Tuner { &self.tuner }
    fn tuner_mut(&mut self) -> &mut Tuner { &mut self.tuner }
}

/// WCAG relative luminance of an sRGB color.
fn lum(c: [f32; 3]) -> f32 {
    let f = |v: f32| { let v = v / 255.0; if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) } };
    0.2126 * f(c[0]) + 0.7152 * f(c[1]) + 0.0722 * f(c[2])
}
fn ratio(a: [f32; 3], b: [f32; 3]) -> f32 { let (x, y) = (lum(a), lum(b)); (x.max(y) + 0.05) / (x.min(y) + 0.05) }
fn rgb(x: u32) -> [f32; 3] { [((x >> 16) & 255) as f32, ((x >> 8) & 255) as f32, (x & 255) as f32] } // ds-ok: contrast maths on the theme's own rgb
/// A token (soft ones laid over `under`) as sRGB.
fn over(t: Col, under: [f32; 3]) -> [f32; 3] {
    let c = t.now();
    let s = rgb(c.rgb); // ds-ok: contrast maths on the theme's own rgb
    [0, 1, 2].map(|i| s[i] * c.a + under[i] * (1.0 - c.a))
}
fn hexish(c: [f32; 3]) -> Hsla { theme::c(((c[0].round() as u32) << 16) | ((c[1].round() as u32) << 8) | c[2].round() as u32) }

/// The tuner page.
pub fn page(lab: &mut Lab, _: &mut Window, cx: &mut Context<Lab>) -> AnyElement {
    let small = |s: String| div().text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_3)).child(s);

    // ---- the tuner's controls, then the name and Save
    let parts = tt::parts(lab, cx);
    let name_now = lab.tuner.name.read(cx).text().trim().to_string();
    let key = tt::slug(&name_now);
    let save = Push::new("tune-save", format!("Save as Theme “{}”", if name_now.is_empty() { "…" } else { &name_now })).tone(Tone::Main).small()
        .disabled(key.is_empty() || key == theme_live::KEY)
        .on_click(cx.listener(|me, _, _, cx| {
            me.tuner.write(cx);
            me.tuner.said = match theme_live::save_to_tokens() {
                Ok(_) => "Saved into design/tokens.json themes; theme.rs and theme.css are written: build to ship it.".into(),
                Err(e) => format!("Not saved: {e}"),
            };
            cx.notify();
        }));
    let use_it = Push::new("tune-use", "Use as Custom").small().text().disabled(theme::theme_key() == theme_live::KEY)
        .on_click(cx.listener(|me, _, _, cx| { me.tuner.write(cx); cx.notify(); }));
    say(lab, "Theme tuner · Start from");
    say(lab, "Theme tuner · Mode");
    say(lab, "Theme tuner · Name");
    say(lab, "Theme tuner · Save as Theme");
    let err = theme_live::LAST_ERROR.lock().unwrap().clone();
    let status = match (&err, lab.tuner.said.as_str()) {
        (Some(e), _) => format!("The custom theme didn't read: {e}"),
        (None, "") => format!("In use: {} · {}", theme::theme().name, theme_live::path().display()),
        (None, s) => s.to_string(),
    };
    let top = div().flex().flex_col().gap(theme::sp(2.))
        .child(div().flex().items_center().gap(theme::sp(3.)).flex_wrap()
            .child(small("Start from".into())).child(parts.from)
            .child(small("Mode".into())).child(parts.mode)
            .child(small("Name".into())).child(div().w(px(theme::H_TRACK * 2.0)).child(lab.tuner.name.clone()))
            .child(save).child(use_it))
        .child(div().text_size(px(theme::T_XS)).text_color(theme::c(if err.is_some() { theme::DANGER } else { theme::FG_3 })).child(status));
    for s in SEEDS { say(lab, format!("Theme tuner · Seeds · {} · {:.*}", s.label, s.dp, lab.tuner.get(s))); }
    say(lab, "Theme tuner · Track palette");
    let (grid, pal_rows, palette_note) = (parts.seeds, parts.palette, parts.palette_note);

    // ---- the track colors: a head and a clip each
    let page_rgb = over(theme::PAGE, [0.0; 3]);
    let mut tracks = div().flex().flex_col().gap(theme::sp(0.5));
    let sounds = [waves::Sound::Drums, waves::Sound::Bass, waves::Sound::Keys, waves::Sound::Vocal, waves::Sound::Pad];
    let names = ["Drums", "Bass", "Keys", "Vocal", "Pad", "Gtr", "Synth", "Strings", "FX", "Room"];
    let mut contrast_tracks = vec![];
    for (k, slot) in project::KEPT.iter().enumerate() {
        let raw = theme::TRACK[*slot as usize];
        let fill = rgb(theme::track_now(raw)); // ds-ok: contrast maths on the theme's own rgb
        let label = over(theme::LABEL.alpha(crate::app::draw::clip_name_a()), fill); // the clip's name as drawn: faint
        // The waveform as app/draw.rs draws it: the track color toward the edge black by the theme's ink.
        let e = rgb(theme::track_ink_to()); // ds-ok: contrast maths on the theme's own rgb
        let ink = { let r = rgb(raw); [0, 1, 2].map(|i| (r[i] * (1.0 - theme::track_ink()) + e[i] * theme::track_ink()).floor()) }; // ds-ok: contrast maths on the theme's own rgb
        contrast_tracks.push((names[k], ratio(label, fill), ratio(ink, fill)));
        say(lab, format!("Theme tuner · Tracks · {}", names[k]));
        let head = div().flex().items_center().gap(theme::sp(1.)).w(px(theme::H_TRACK * 2.5)).h(px(theme::H_TRACK - 2.0)).flex_none()
            .bg(theme::c(theme::FILL_2))
            .child(div().flex().items_center().justify_center().w(px(theme::H_CTL_SM)).h(px(theme::H_CTL_SM)).flex_none().bg(theme::c(raw))
                .text_size(px(theme::T_XS)).text_color(theme::c(theme::LABEL)).child((k + 1).to_string()))
            .child(div().text_size(px(theme::T_XS)).text_color(theme::c(theme::FG)).child(names[k]));
        let shown = waves::shown(waves::clip(&format!("tune{k}"), names[k], Some(sounds[k % sounds.len()])), raw, Some(sounds[k % sounds.len()]));
        tracks = tracks.child(div().flex().items_center().gap(theme::sp(0.5)).child(head)
            .child(waves::draw_look(shown, theme::H_TRACK * 7.0, theme::H_TRACK - 2.0, theme::track_ink(), 1.0)));
    }

    // ---- audio clips with waveforms (Leo 2026-12-04, "show waveforms"): a drum loop, a bass and a vocal in every track
    // color, at a track's default height and a tall one, painted as the app paints a clip; they follow every drag.
    let audio = [(waves::Sound::Drums, "Drums"), (waves::Sound::Bass, "Bass"), (waves::Sound::Vocal, "Vocal")];
    let strip = |h: f32, tag: &str| {
        let mut row = div().flex().flex_wrap().gap(theme::sp(1.));
        for (k, slot) in project::KEPT.iter().enumerate() {
            let raw = theme::TRACK[*slot as usize];
            let (snd, n) = audio[k % audio.len()];
            let c = waves::shown(waves::clip(&format!("tune-{tag}{k}"), n, Some(snd)), raw, Some(snd));
            row = row.child(waves::draw_look(c, theme::H_TRACK * 3.5, h, theme::track_ink(), 1.0));
        }
        row
    };
    say(lab, "Theme tuner · Audio clips · default height and tall");
    let audio_clips = div().flex().flex_col().gap(theme::sp(2.)).child(strip(theme::H_TRACK - 2.0, "n")).child(strip(theme::H_TRACK * 2.5, "t"));

    // ---- contrast: WCAG ratios, low ones marked (text 4.5, Text 3 and graphics 3)
    let float_rgb = over(theme::FLOAT, [0.0; 3]);
    let well = over(theme::WELL, page_rgb);
    let surfaces = [("Page", page_rgb), ("Float", float_rgb), ("Well", well), ("Fill 2", over(theme::FILL_2, page_rgb)),
        ("Fill 3", over(theme::FILL_3, page_rgb)), ("Fill 4", over(theme::FILL_4, page_rgb))];
    let cell = |r: f32, min: f32, bg: [f32; 3], fg: [f32; 3]| {
        let low = r < min;
        div().w(px(theme::H_TRACK * 1.1)).flex_none().flex().items_center().gap(theme::sp(1.))
            .child(div().px(theme::sp(1.)).bg(hexish(bg)).text_color(hexish(fg)).text_size(px(theme::T_XS)).child("Aa"))
            .child(div().text_size(px(theme::T_XS)).text_color(theme::c(if low { theme::DANGER } else { theme::FG_2 }))
                .when(low, |d| d.font_weight(FontWeight::MEDIUM)).child(format!("{r:.1}{}", if low { " low" } else { "" })))
            .into_any_element()
    };
    let head_row = |cols: &[&str]| {
        let mut r = div().flex().gap(theme::sp(2.)).child(div().w(px(theme::H_TRACK * 1.5)).flex_none());
        for c in cols { r = r.child(div().w(px(theme::H_TRACK * 1.1)).flex_none().text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_3)).child(c.to_string())); }
        r
    };
    let mut table = div().flex().flex_col().gap(theme::sp(1.)).child(head_row(&surfaces.map(|s| s.0)));
    let mut lows = 0;
    for (name, tok, min) in [("Text", theme::FG, 4.5), ("Text 2", theme::FG_2, 4.5), ("Text 3", theme::FG_3, 3.0)] {
        let mut r = div().flex().gap(theme::sp(2.)).child(div().w(px(theme::H_TRACK * 1.5)).flex_none().text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_2)).child(format!("{name} (needs {min})")));
        for (sn, bg) in surfaces {
            let fg = over(tok, bg);
            let x = ratio(fg, bg);
            if x < min { lows += 1; }
            say(lab, format!("Theme tuner · Contrast · {name} on {sn} · {x:.1}"));
            r = r.child(cell(x, min, bg, fg));
        }
        table = table.child(r);
    }
    let mut tr = div().flex().flex_col().gap(theme::sp(1.)).child(head_row(&["Clip name (4.5)", "Waveform (3)"]));
    for (k, (n, l, w)) in contrast_tracks.iter().enumerate() {
        if *l < 4.5 { lows += 1; }
        if *w < 3.0 { lows += 1; }
        let raw = theme::TRACK[project::KEPT[k] as usize];
        let fill = rgb(theme::track_now(raw)); // ds-ok: contrast maths on the theme's own rgb
        let e = rgb(theme::track_ink_to()); // ds-ok: contrast maths on the theme's own rgb
        let ink = { let r = rgb(raw); [0, 1, 2].map(|i| (r[i] * (1.0 - theme::track_ink()) + e[i] * theme::track_ink()).floor()) }; // ds-ok: contrast maths on the theme's own rgb
        say(lab, format!("Theme tuner · Contrast · {n} · label {l:.1} · waveform {w:.1}"));
        tr = tr.child(div().flex().gap(theme::sp(2.)).child(div().w(px(theme::H_TRACK * 1.5)).flex_none().text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_2)).child(n.to_string()))
            .child(cell(*l, 4.5, fill, over(theme::LABEL.alpha(crate::app::draw::clip_name_a()), fill))).child(cell(*w, 3.0, fill, ink)));
    }
    let acc = over(theme::ACCENT, page_rgb);
    let on = over(theme::ON_ACCENT, acc);
    let a = ratio(on, acc);
    if a < 4.5 { lows += 1; }
    say(lab, format!("Theme tuner · Contrast · On accent · {a:.1}"));
    let accent = div().flex().gap(theme::sp(2.)).child(div().w(px(theme::H_TRACK * 1.5)).flex_none().text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_2)).child("On accent (4.5)")).child(cell(a, 4.5, acc, on));
    let sum = if lows == 0 { "Every pair passes.".to_string() } else { format!("{lows} pairs low (marked).") };

    div().flex().flex_col()
        .child(section("Theme", top))
        .child(section("Seeds: hold one and move up or down, Shift finer; each move writes the custom theme", div().flex().flex_col().gap(theme::sp(1.)).child(grid).children(palette_note)))
        .child(section("Track palette: any theme's (the d3 schemes too) over this theme's greys; each color's L, C and H", pal_rows))
        .child(section("Track colors: the head's number and the clip's name in Label, the waveform in the theme's ink", tracks))
        .child(section("Audio clips: drums, bass and vocal in each track color, a track's height and tall", audio_clips))
        .child(section(&format!("Contrast (WCAG): text on the surfaces · {sum}"), table))
        .child(section("Contrast: on each track color", tr))
        .child(section("Contrast: on the accent", accent))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Black on white is 21:1 and a color on itself 1:1 (WCAG's own ends).
    #[test]
    fn contrast_is_wcag() {
        assert!((ratio([0.0; 3], [255.0; 3]) - 21.0).abs() < 0.01);
        assert!((ratio([120.0, 30.0, 200.0], [120.0, 30.0, 200.0]) - 1.0).abs() < 1e-6);
    }
}
