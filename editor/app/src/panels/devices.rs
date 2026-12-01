//! The device chain under the tracks (web arrange/ui/TrackView.tsx, Live's Device View): the selected track's
//! plug-ins left to right in play order as cards (title bar with its on light and name, then maker, format, the preset
//! it has loaded and its kind), racks as one card listing their plug-ins, folded ones as 22 px strips with the name
//! written bottom to top. Reads only for now: inserts and their writes belong to the mixer work, which adds the
//! buttons here once its edit ops land (bypass, fold, reorder, Open plug-in window).
use super::state::Doc;
use crate::kit::theme;
use gpui::{Context, Entity, FontWeight, Subscription, Window, div, prelude::*, px};
use project::types::{FxSlot, Track};

pub const HEIGHT: f32 = 304.0; // Detail View: a fixed 304 px (Leo 2026-10-28)
const CARD_W: f32 = 196.0;
const FOLDED_W: f32 = 22.0;

/// A card in the chain: one plug-in, or a rack with its plug-ins.
#[derive(Clone, Debug, PartialEq)]
pub enum Card {
    Slot { key: String, name: String, maker: String, kind: String, preset: Option<String>, on: bool, folded: bool },
    Rack { id: String, name: String, on: bool, folded: bool, inner: Vec<String> },
}

fn preset_name(s: &FxSlot) -> Option<String> {
    s.preset.as_ref().and_then(|p| p.get("name").and_then(|n| n.as_str()).map(str::to_string))
}

fn slot_card(s: &FxSlot) -> Card {
    let kind = if s.inst { "Instrument" } else if s.kit { "Kit" } else { "Effect" };
    Card::Slot {
        key: s.key.clone(),
        name: if s.name.is_empty() { s.plugin.clone() } else { s.name.clone() },
        maker: [s.vendor.as_str(), &s.format.to_uppercase()].iter().filter(|x| !x.is_empty()).cloned().collect::<Vec<_>>().join(" · "),
        kind: kind.into(),
        preset: preset_name(s),
        on: !s.bypass,
        folded: s.folded,
    }
}

/// The track's chain in play order: loose plug-ins and racks by position, a rack's plug-ins inside it.
pub fn cards(t: &Track) -> Vec<Card> {
    let mut slots: Vec<&FxSlot> = t.fx.iter().collect();
    slots.sort_by(|a, b| a.pos.partial_cmp(&b.pos).unwrap_or(std::cmp::Ordering::Equal));
    let mut out = vec![];
    let mut seen_rack = std::collections::BTreeSet::new();
    for s in slots {
        match &s.rack {
            None => out.push(slot_card(s)),
            Some(r) if seen_rack.insert(r.clone()) => {
                let rack = t.racks.iter().find(|x| &x.id == r);
                let mut inner: Vec<&FxSlot> = t.fx.iter().filter(|x| x.rack.as_ref() == Some(r)).collect();
                inner.sort_by(|a, b| a.pos.partial_cmp(&b.pos).unwrap_or(std::cmp::Ordering::Equal));
                out.push(Card::Rack {
                    id: r.clone(),
                    name: rack.map(|x| x.name.clone()).filter(|n| !n.is_empty()).unwrap_or_else(|| "Rack".into()),
                    on: !rack.is_some_and(|x| x.bypass),
                    folded: rack.is_some_and(|x| x.folded),
                    inner: inner.iter().map(|x| if x.name.is_empty() { x.plugin.clone() } else { x.name.clone() }).collect(),
                });
            }
            Some(_) => {}
        }
    }
    out
}

pub struct DevicePanel {
    doc: Entity<Doc>,
    _subs: Vec<Subscription>,
}

impl DevicePanel {
    pub fn new(doc: Entity<Doc>, cx: &mut Context<Self>) -> Self {
        let subs = vec![cx.observe(&doc, |_, _, cx| cx.notify())];
        DevicePanel { doc, _subs: subs }
    }
}

fn light(on: bool) -> impl IntoElement {
    div().flex_none().size(theme::sp(2.)).rounded_full().bg(theme::c(if on { theme::WARNING } else { theme::FILL_4 }))
}

fn folded(id: String, name: String, on: bool) -> impl IntoElement {
    // Name bottom to top; GPUI has no rotated text yet, so the letters stack.
    div()
        .id(gpui::SharedString::from(id))
        .flex()
        .flex_col()
        .items_center()
        .gap(theme::sp(0.5))
        .w(px(FOLDED_W))
        .h_full()
        .py(theme::sp(1.5))
        .rounded(px(theme::R2))
        .bg(theme::c(theme::FILL_2))
        .text_size(px(theme::T_MICRO))
        .text_color(theme::c(theme::FG_2))
        .child(light(on))
        .children(name.chars().take(14).map(|ch| div().child(ch.to_string())))
}

fn card_frame(id: String, title: String, on: bool) -> gpui::Stateful<gpui::Div> {
    div()
        .id(gpui::SharedString::from(id))
        .flex()
        .flex_col()
        .flex_none()
        .w(px(CARD_W))
        .h_full()
        .rounded(px(theme::R2))
        .bg(theme::c(theme::FILL_2))
        .border_1()
        .border_color(theme::c(theme::EDGE))
        .child(
            div()
                .flex()
                .items_center()
                .gap(theme::sp(1.5))
                .min_h(px(theme::H_CTL_SM))
                .px(theme::sp(1.5))
                .bg(theme::c(theme::FILL_2))
                .text_size(px(theme::T_SM))
                .font_weight(FontWeight::MEDIUM)
                .child(light(on))
                .child(div().flex_1().child(title)),
        )
}

fn line(label: &str, value: String) -> impl IntoElement {
    div()
        .flex()
        .gap(theme::sp(1.5))
        .text_size(px(theme::T_XS))
        .child(div().w(theme::sp(12.)).flex_none().text_color(theme::c(theme::FG_3)).child(label.to_string()))
        .child(div().flex_1().text_color(theme::c(theme::FG)).child(value))
}

impl Render for DevicePanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let d = self.doc.read(cx);
        let track = d.selected_track.as_ref().and_then(|id| {
            d.song.tracks.iter().chain(d.song.returns.iter()).chain(d.song.main.iter()).find(|t| &t.id == id).cloned()
        });
        let base = div()
            .id("devices")
            .flex()
            .gap(theme::sp(1.))
            .h(px(HEIGHT))
            .w_full()
            .p(theme::sp(1.5))
            .bg(theme::c(theme::PAGE))
            .border_t_1()
            .border_color(theme::c(theme::EDGE))
            .text_color(theme::c(theme::FG))
            .overflow_x_scroll();
        let Some(t) = track else {
            return base.child(note("Select a track to see its plug-ins.")).into_any_element();
        };
        let cards = cards(&t);
        if cards.is_empty() {
            return base.child(note(&format!("{} has no plug-ins. Drag one here from Plug-ins in the browser.", t.name))).into_any_element();
        }
        base.children(cards.into_iter().map(|c| match c {
            Card::Slot { key, name, folded: true, on, .. } => folded(key, name, on).into_any_element(),
            Card::Rack { id, name, folded: true, on, .. } => folded(id, name, on).into_any_element(),
            Card::Slot { key, name, maker, kind, preset, on, .. } => card_frame(key, name, on)
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(theme::sp(1.))
                        .p(theme::sp(2.))
                        .child(line("Maker", maker))
                        .child(line("Kind", kind))
                        .child(line("Sound", preset.unwrap_or_else(|| "Its own settings".into())))
                        .when(!on, |d| d.child(line("", "Off: plays without it".into()))),
                )
                .into_any_element(),
            Card::Rack { id, name, on, inner, .. } => card_frame(id, name, on)
                .child(
                    div().flex().flex_col().gap(theme::sp(0.5)).p(theme::sp(2.)).children(
                        inner.into_iter().map(|n| div().text_size(px(theme::T_XS)).child(n)),
                    ),
                )
                .into_any_element(),
        }))
        .into_any_element()
    }
}

fn note(s: &str) -> impl IntoElement {
    div().p(theme::sp(2.5)).text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_3)).child(s.to_string())
}
