//! The selected automation points, typed (web ui/Bottom.tsx PointProps; Bitwig's point Inspector, Leo 2026-10-31): in the
//! Clip View's place while points on a lane are picked. Time moves them (several keep their spacing), Value sets them
//! all, Hold keeps each one's value until the next point. Typed values go in on Return; Esc puts the point's value
//! back. Each is one named Undo step through the lane's own planner.
use super::state::Doc;
use crate::kit::{theme, FieldEvent, Push, TextField, Tone};
use crate::lanes::{ops, plan, values, Lanes};
use gpui::{Context, Entity, Focusable, Subscription, Window, div, prelude::*, px};
use project::types::AutoPt;

const LABEL_W: f32 = crate::kit::theme::P_LABEL;
const FIELD_W: f32 = crate::kit::theme::P_FIELD;
const COL_W: f32 = crate::kit::theme::P_PANEL;
const NOTE_W: f32 = crate::kit::theme::P_PANEL_LG;

pub struct PointPanel {
    doc: Entity<Doc>,
    lanes: Entity<Lanes>,
    time: Entity<TextField>,
    value: Entity<TextField>,
    /// The lane the fields last showed, and per field the point value it shows (None: not shown yet), so an edit elsewhere
    /// (a drag, Undo) refreshes each field on its own; a field held back by focus keeps its old mark and is retried.
    shown: Option<(String, String)>,
    time_at: Option<f64>,
    value_at: Option<f64>,
    _subs: Vec<Subscription>,
}

impl PointPanel {
    pub fn new(doc: Entity<Doc>, lanes: Entity<Lanes>, cx: &mut Context<Self>) -> Self {
        let field = |cx: &mut Context<Self>| cx.new(|cx| { let mut t = TextField::number(cx).light(); crate::panels::state::Doc::drag_writes(&doc, &mut t); t });
        let (time, value) = (field(cx), field(cx));
        let mut subs = vec![cx.observe(&doc, |_, _, cx| cx.notify()), cx.observe(&lanes, |_, _, cx| cx.notify())];
        for (e, is_time) in [(time.clone(), true), (value.clone(), false)] {
            subs.push(cx.subscribe(&e, move |this: &mut Self, _, ev: &FieldEvent, cx| match ev {
                FieldEvent::Submit(s) => { this.apply(is_time, s.trim(), cx); this.forget(); cx.notify(); }
                FieldEvent::Cancel => { this.forget(); cx.notify(); }
                FieldEvent::Changed(_) => {}
            }));
        }
        PointPanel { doc, lanes, time, value, shown: None, time_at: None, value_at: None, _subs: subs }
    }

    /// The picked points as the song has them now: (node, target, points in tick order).
    fn picked(&self, cx: &gpui::App) -> Option<(String, String, Vec<AutoPt>)> {
        let (node, target, ids) = self.lanes.read(cx).picked()?;
        let song = self.doc.read(cx).song.clone();
        let pts: Vec<AutoPt> = ops::points(&song, &node, &target).iter().filter(|p| ids.contains(&p.id)).cloned().collect();
        (!pts.is_empty()).then_some((node, target, pts))
    }
    /// Whether any point is picked (the shell shows this panel then).
    pub fn active(&self, cx: &gpui::App) -> bool { self.picked(cx).is_some() }

    fn apply(&mut self, is_time: bool, s: &str, cx: &mut Context<Self>) {
        let Some((node, target, pts)) = self.picked(cx) else { return };
        let song = self.doc.read(cx).song.clone();
        let edit = if is_time {
            let Some(map) = song.tempo.as_ref() else { return };
            let Some(t) = crate::timefmt::parse_pos(map, s) else { return };
            plan::shift_points(&node, &target, &pts, t.round() - pts[0].tick)
        } else {
            let Some(v) = values::parse_field(&target, s) else { return };
            plan::set_values(&node, &target, &pts, v)
        };
        ops::commit(&self.doc, &edit, cx);
    }
    fn hold(&mut self, cx: &mut Context<Self>) {
        let Some((node, target, pts)) = self.picked(cx) else { return };
        let song = self.doc.read(cx).song.clone();
        let ids: Vec<String> = pts.iter().map(|p| p.id.clone()).collect();
        ops::commit(&self.doc, &plan::toggle_hold(&node, &target, ops::points(&song, &node, &target), &ids), cx);
    }

    /// The fields show nothing yet: the next draw writes both.
    fn forget(&mut self) { self.shown = None; self.time_at = None; self.value_at = None; }

    fn refresh(&mut self, node: &str, target: &str, first: &AutoPt, window: &Window, cx: &mut Context<Self>) {
        let lane = (node.to_string(), target.to_string());
        if self.shown.as_ref() != Some(&lane) { self.time_at = None; self.value_at = None; self.shown = Some(lane); }
        let song = self.doc.read(cx).song.clone();
        let at = song.tempo.as_ref().map(|m| crate::timefmt::pos(m, first.tick)).unwrap_or_default();
        let fresh = self.time_at.is_none() && self.value_at.is_none();
        let (te, ve) = (self.time.clone(), self.value.clone());
        // A field being typed in keeps its draft; its mark stays old, so it follows the point once focus leaves.
        if self.time_at != Some(first.tick) && (fresh || !te.read(cx).focus_handle(cx).is_focused(window)) {
            te.update(cx, |x, cx| x.set_text(at, cx));
            self.time_at = Some(first.tick);
        }
        if self.value_at != Some(first.v) && (fresh || !ve.read(cx).focus_handle(cx).is_focused(window)) {
            ve.update(cx, |x, cx| x.set_text(values::field_text(target, first.v), cx));
            self.value_at = Some(first.v);
        }
    }
}

fn label(s: &str) -> impl IntoElement {
    div().w(px(LABEL_W)).flex_none().text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_3)).child(s.to_string())
}
fn row() -> gpui::Div { div().flex().items_center().gap(theme::sp(1.5)).min_h(px(theme::H_CTL_SM)) }

impl Render for PointPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let base = div().id("point-props").flex().h_full().w_full().bg(theme::c(theme::PAGE)).text_color(theme::c(theme::FG)).text_size(px(theme::T_XS));
        let Some((node, target, pts)) = self.picked(cx) else {
            return base.p(theme::sp(2.5)).text_color(theme::c(theme::FG_2)).child("Select automation points to see their time and value.").into_any_element();
        };
        self.refresh(&node, &target, &pts[0], window, cx);
        let song = self.doc.read(cx).song.clone();
        let all = ops::points(&song, &node, &target);
        let ids: Vec<String> = pts.iter().map(|p| p.id.clone()).collect();
        let holdable = ids.iter().any(|id| plan::can_hold(all, id));
        let held = ids.iter().all(|id| plan::is_held(all, id));
        let same = pts.iter().all(|p| (p.v - pts[0].v).abs() < 1e-6);
        let unit = match target.as_str() { "vol" => " dB", "pan" => "", _ => " %" };
        let me = cx.entity().downgrade();
        let left = div().flex().flex_col().gap(theme::sp(1.)).w(px(COL_W)).flex_none().p(theme::sp(2.5))
            .child(div().text_color(theme::c(theme::FG_2)).child(format!("{} · {} point{}", values::name(&target), pts.len(), if pts.len() == 1 { "" } else { "s" })))
            .child(row().child(label("Time")).child(div().w(px(FIELD_W)).flex_none().child(self.time.clone())))
            .child(row().child(label("Value")).child(div().w(px(FIELD_W)).flex_none().child(self.value.clone()))
                .child(div().text_color(theme::c(theme::FG_2)).child(unit.trim().to_string()))
                .when(!same, |d| d.child(div().text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_2)).child("first point; typing sets all"))))
            .child(row().child(label("Hold")).child(Push::new("point-hold", if held { "On" } else { "Off" }).small().tone(if held { Tone::Main } else { Tone::Plain })
                .disabled(!holdable).on_click(move |_, _, cx| { me.update(cx, |p, cx| p.hold(cx)).ok(); }))
                .child(div().text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_2)).child(if holdable { "Keeps the value until the next point, then jumps." } else { "The last point holds already." })));
        base.child(left)
            .child(div().p(theme::sp(2.5)).max_w(px(NOTE_W)).text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_2))
                .child("Drag points on the lane to move them, or type here. Several points move together and keep their spacing. Hold is also in the lane's right-click menu."))
            .into_any_element()
    }
}
