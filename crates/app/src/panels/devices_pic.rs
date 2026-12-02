//! The picture on a plug-in's card (web FxPicture.tsx, drawn by editor_core::picture): a compressor's or gate's transfer
//! curve with its threshold marked and the ratio and threshold written beside it. Colors are tokens.
use super::*;
use crate::kit::theme;
use editor_core::picture::Dyn;
use gpui::{PathBuilder, point};

const SIZE: f32 = 58.0; // ds-ok: the picture's square, as the web's 64 px display less its padding

impl DevicePanel {
    /// The picture of a card, or None (the card keeps its knobs).
    pub(super) fn card_picture(&self, t: &Track, s: &FxSlot, cx: &gpui::App) -> Option<gpui::AnyElement> {
        let live = self.live.as_ref().and_then(|f| f(cx))?;
        let ps = live.plug_params.lock().unwrap().list(&t.id, &s.key).cloned()?;
        let d = editor_core::picture::dynamics(s.look.kind.as_deref(), &super::shown_name(s), &ps)?;
        Some(dyn_picture(d, &s.key))
    }
}

fn dyn_picture(d: Dyn, key: &str) -> gpui::AnyElement {
    let words = d.words();
    let label = if d.gate { "Gate".to_string() } else { format!("{}:1", if d.ratio >= 20.0 { "∞".into() } else { format!("{:.1}", d.ratio) }) };
    let th = format!("{:.1} dB", d.th).replace('-', "−");
    let d2 = d.clone();
    div().id(SharedString::from(format!("fx-picture-{key}"))).flex().items_center().gap(theme::sp(2.)).h(px(SIZE + 6.)).px(theme::sp(1.)).rounded(px(theme::R1)).bg(theme::c(theme::PAGE))
        .role(gpui::Role::Image).aria_label(SharedString::from(words))
        .child(gpui::canvas(|_, _, _| (), move |b, _, window, _| {
            let (ox, oy) = (f32::from(b.origin.x), f32::from(b.origin.y));
            let s = SIZE;
            let x = |db: f64| ox + ((db + 60.0) / 60.0) as f32 * s;
            let y = |db: f64| oy + s - ((db + 60.0) / 60.0) as f32 * s;
            let line = |window: &mut gpui::Window, pts: Vec<(f32, f32)>, w: f32, col: theme::Col| {
                let mut pb = PathBuilder::stroke(px(w));
                for (i, (a, c)) in pts.iter().enumerate() { if i == 0 { pb.move_to(point(px(*a), px(*c))) } else { pb.line_to(point(px(*a), px(*c))) } }
                if let Ok(p) = pb.build() { window.paint_path(p, theme::c(col)); }
            };
            line(window, vec![(ox, oy), (ox + s, oy), (ox + s, oy + s), (ox, oy + s), (ox, oy)], 1.0, theme::FILL_3_SOLID);
            line(window, vec![(x(-60.0), y(-60.0)), (x(0.0), y(0.0))], 1.0, theme::FILL_3_SOLID);
            line(window, (-60..=0).map(|i| (x(i as f64), y(d2.out(i as f64)))).collect(), 1.5, theme::ACCENT);
            let t = d2.th.max(-60.0);
            let (mx, my) = (x(t), y(d2.out(t)));
            line(window, vec![(mx - 2.0, my), (mx + 2.0, my)], 4.0, theme::WARNING);
        }).size(px(SIZE)).flex_none())
        .child(div().flex().flex_col().text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_2))
            .child(label).child(th).children(d.approx.then(|| "about".to_string())))
        .into_any_element()
}
