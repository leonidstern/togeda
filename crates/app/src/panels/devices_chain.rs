//! Track View's chain parts beside the cards: the "+" in each gap between cards (pick 15), which opens the picker for
//! there, and what scripts read of Track View. The inserts list and the track strip that stood left of the cards were
//! removed (Leo 2026-12-07, "also remove inserts", "and in/out panel"): Track View is the cards alone.
use super::*;

/// What a frame of Track View counted.
pub struct ChainUi {
    /// Cards drawn with a foot this frame (scripts check slim cards: 0 while nothing plays).
    pub feet: usize,
}

impl ChainUi {
    pub fn new() -> Self { ChainUi { feet: 0 } }
}

/// The gap between cards (Leo 2026-12-07): as wide as the "+", which fills it with the meter under it; the panel's grey
/// shows through, never the page.
pub const GAP_W: f32 = theme::H_CTL_SM;

/// A gap between cards as part of one rack: the card grey, the head band across its top (holding `head`), `meter` under.
fn gap_col(head: Option<gpui::AnyElement>, meter: Option<gpui::AnyElement>) -> gpui::AnyElement {
    div().flex().flex_col().flex_none().items_center().w(px(GAP_W)).h_full().bg(theme::c(theme::FILL_2_TWICE_SOLID))
        .child(div().flex().flex_none().items_center().justify_center().w_full().h(theme::sp(5.)).bg(theme::c(theme::FILL_2)).children(head))
        .children(meter.map(|m| div().flex().flex_1().min_h_0().child(m)))
        .into_any_element()
}

impl DevicePanel {
    /// Pick 15: the "+" in the gap before `index` of the chain (`t.fx` order; its end: the length), over the meter
    /// there if any. It opens the picker for that place.
    pub(super) fn gap(&mut self, index: usize, before: Option<&str>, meter: Option<gpui::AnyElement>, cx: &mut Context<Self>) -> gpui::AnyElement {
        let said = match before { Some(n) => format!("Insert Plug-in before {n}"), None => "Insert Plug-in at the end".into() };
        let plus = crate::targets::mark(div().id(SharedString::from(format!("fx-insert-{index}"))), &said, "control").role(gpui::Role::Button).aria_label(said.clone())
            .flex().flex_none().items_center().justify_center().size(px(theme::H_CTL_SM)).rounded(px(theme::R1))
            .hover(|s| s.bg(theme::c(theme::FILL_3)))
            .child(crate::kit::icon::glyph(crate::kit::icon::Icon::Plus, theme::ICON).text_color(theme::c(theme::FG_2)))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |p, _, w, cx| { cx.stop_propagation(); p.open_picker(Pick::Insert(index), w, cx) }));
        // The gap itself (Leo 2026-12-07, "stitched with +", then "still not feels cohesive"): one rack, so the gap is
        // the cards' own grey with their head band running through it, the "+" in the band and the meter under it.
        gap_col(Some(crate::info::tip(plus, said).into_any_element()), meter)
    }

    /// A gap with no "+" (Review, a Change with Claude chat): the same column, the meter in it.
    pub(super) fn plain_gap(meter: Option<gpui::AnyElement>) -> gpui::AnyElement { gap_col(None, meter) }

    /// Scripts: what Track View shows (Shell::glance).
    pub fn glance(&self, cx: &gpui::App) -> Vec<(&'static str, String)> {
        let t = self.track(cx);
        let names = |f: &dyn Fn(&FxSlot) -> bool| t.as_ref().map_or(String::new(), |t| {
            let mut v: Vec<&FxSlot> = t.fx.iter().filter(|s| f(s)).collect();
            v.sort_by(|a, b| a.pos.partial_cmp(&b.pos).unwrap_or(std::cmp::Ordering::Equal));
            v.iter().map(|s| shown_name(s)).collect::<Vec<_>>().join(", ")
        });
        vec![
            ("fx_view", self.view.code().to_string()),
            ("fx_order", names(&|_| true)),
            ("fx_bypassed", names(&|s| s.bypass)),
            ("fx_feet", self.chain.feet.to_string()),
            ("fx_selected", self.sel.len().to_string()),
            // The picker open in place of Add Plug-in: "add", "insert 3" (before the chain's fourth), "swap".
            ("fx_pick", match &self.pick { Some(Pick::Add) => "add".into(), Some(Pick::Insert(i)) => format!("insert {i}"), Some(Pick::Swap(_)) => "swap".into(), None => String::new() }),
        ]
    }
}
