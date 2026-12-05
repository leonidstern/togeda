//! A panel floating over the window beside the timeline (Strip Silence, Quantize Audio: one at a time, as the web's
//! side panels), so the preview on the clips shows while its settings change. Its title drags it anywhere on screen,
//! off the clips it previews; it may cover the Clip View, never the menus.
use super::Timeline;
use crate::kit::{theme, Push};
use gpui::{AnyElement, Context, IntoElement, div, prelude::*, px};

/// Where the panel is: where it was dragged (window coordinates), the press moving it, and the window's size.
#[derive(Default)]
pub struct Float {
    at: Option<(f32, f32)>,
    drag: Option<(f32, f32, (f32, f32))>,
    room: (f32, f32),
    /// The panel's own height, measured when it last drew (0 until then): no panel guesses its height.
    h: std::rc::Rc<std::cell::Cell<f32>>,
}

impl Timeline {
    /// The panel's place: where it was dragged, else at the window's right edge level with the lanes' top (over the
    /// side panel rather than the clips it previews); kept whole on screen.
    fn float_at(&self, w: f32) -> (f32, f32) {
        let (_, oy, _, _) = self.area.get();
        let f = &self.float;
        let h = f.h.get();
        let (x, y) = f.at.unwrap_or((f.room.0 - w - f32::from(theme::sp(2.)), oy + theme::H_RULER + f32::from(theme::sp(2.))));
        (x.clamp(0.0, (f.room.0 - w).max(0.0)), y.clamp(0.0, (f.room.1 - h).max(0.0)))
    }

    /// The panel: `title` (it drags), Close (`close`), then `body`; `w` wide, as tall as it draws (measured, kept on screen).
    pub(super) fn float_panel(&mut self, id: &'static str, title: &'static str, w: f32, room: (f32, f32),
        close: fn(&mut Timeline, &mut Context<Timeline>), body: impl IntoElement, cx: &mut Context<Self>) -> AnyElement {
        self.float.room = room;
        let at = self.float_at(w);
        let dragging = self.float.drag.is_some();
        let me = cx.entity().downgrade();
        let (m1, m2, m3, m4) = (me.clone(), me.clone(), me.clone(), me);
        // Its height as drawn: a change places it again, so its foot stays on screen.
        let kept = self.float.h.clone();
        let measure = gpui::canvas(move |b, _, cx| {
            let h = f32::from(b.size.height);
            if (kept.get() - h).abs() > 0.5 { kept.set(h); m4.update(cx, |_, cx| cx.notify()).ok(); }
        }, |_, _, _, _| ()).absolute().top_0().left_0().size_full();
        // While its title is held, the pointer anywhere moves it.
        let follow = gpui::canvas(|_, _, _| (), move |_, _, window, _| {
            if !dragging { return; }
            let m = m3.clone();
            window.on_mouse_event(move |ev: &gpui::MouseMoveEvent, _, _, cx| {
                m.update(cx, |t, cx| if let Some((x0, y0, o)) = t.float.drag {
                    t.float.at = Some((o.0 + f32::from(ev.position.x) - x0, o.1 + f32::from(ev.position.y) - y0));
                    t.float.at = Some(t.float_at(w));
                    cx.notify();
                }).ok();
            });
            let m = m3.clone();
            window.on_mouse_event(move |_: &gpui::MouseUpEvent, _, _, cx| {
                m.update(cx, |t, cx| if t.float.drag.take().is_some() { cx.notify(); }).ok();
            });
        }).absolute().size_0();
        let panel = div()
            .id(id)
            .role(gpui::Role::Dialog)
            .aria_label(title)
            .occlude()
            .w(px(w))
            .flex()
            .flex_col()
            .gap(theme::sp(1.5))
            .p(px(theme::INSET_PANEL))
            .rounded(px(theme::R2))
            .bg(theme::c(theme::FLOAT))
            .border_1()
            .border_color(crate::kit::line::outline())
            .shadow(theme::shadow_pop())
            .text_color(theme::c(theme::FG))
            .text_size(px(theme::T_BASE))
            .relative()
            // It floats over everything, the Chat too: what is under it isn't pressed (monkey 2026-12-04, a real
            // project: Quantize Audio's track pop-up read as overlapping a Chat row's More).
            .child(crate::targets::cover_all())
            .child(follow)
            .child(measure)
            .child(div().id("float-title").flex().items_center().h(px(theme::H_CTL)).gap(theme::sp(2.)).cursor_grab()
                .on_mouse_down(gpui::MouseButton::Left, move |ev, _, cx| {
                    m1.update(cx, |t, cx| { t.float.drag = Some((f32::from(ev.position.x), f32::from(ev.position.y), at)); cx.notify(); }).ok();
                })
                .child(div().flex_1().font_weight(gpui::FontWeight::NORMAL).child(title))
                .child(Push::new("float-close", "Close").small().on_click(move |_, _, cx| { m2.update(cx, |t, cx| close(t, cx)).ok(); })))
            .child(body);
        gpui::deferred(gpui::anchored().position(gpui::point(px(at.0), px(at.1))).child(panel)).into_any_element()
    }
}

/// A line of small text in the panel.
pub fn small(t: impl Into<gpui::SharedString>, c: theme::Col) -> gpui::Div { div().text_size(px(theme::T_XS)).text_color(theme::c(c)).child(t.into()) }
