//! Track View's chain parts beside the cards: the "+" in each gap between cards (pick 15), which shows the browser's
//! plug-ins for there (its gap marked in the accent while it waits), and what scripts read of Track View. The inserts list and the track strip that stood left of the cards were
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

/// A gap between cards (Bitwig's chain, Leo 2026-12-07 "maybe plugins like this?"): the cards' grey, the "+" in the
/// middle of its height and the meter standing on its foot, under the "+". `marked`: a plug-in picked in the browser
/// goes here, shown as a drop is (1 px of the accent down the gap's middle, the "+" on it a picked box).
fn gap_col(head: Option<gpui::AnyElement>, meter: Option<gpui::AnyElement>, bg: Option<theme::Col>, marked: bool) -> gpui::AnyElement {
    div().relative().flex().flex_col().flex_none().items_center().w(px(GAP_W)).h_full().map(|d| match bg { Some(c) => d.bg(theme::c(c)), None => d })
        .when(marked, |d| d.child(div().absolute().top_0().bottom_0().left(px((GAP_W - theme::LINE_W) / 2.0)).w(px(theme::LINE_W)).bg(theme::c(theme::ACCENT))))
        .child(div().flex().flex_1().min_h_0().items_center().justify_center().w_full().children(head))
        // The meter's room is kept with no meter too, so every "+" sits at one height.
        .child(div().flex().flex_none().h(gpui::relative(METER_H)).children(meter))
        .into_any_element()
}

/// How much of a gap's height its meter stands in (the lower part, as Bitwig's).
pub const METER_H: f32 = 0.4;

impl DevicePanel {
    /// Pick 15: the "+" in the gap before `index` of the chain (`t.fx` order; its end: the length), over the meter
    /// there if any. It shows the browser's plug-ins for that place.
    pub(super) fn gap(&mut self, index: usize, before: Option<&str>, meter: Option<gpui::AnyElement>, cx: &mut Context<Self>) -> gpui::AnyElement {
        self.gap_in(index, None, before, meter, cx)
    }

    /// A gap inside a rack (`rack`): its "+" adds into that rack, at `index` of the chain. The rack's inside is a shade
    /// lighter, so its gaps keep that shade.
    pub(super) fn gap_in(&mut self, index: usize, rack: Option<&str>, before: Option<&str>, meter: Option<gpui::AnyElement>, cx: &mut Context<Self>) -> gpui::AnyElement {
        let said = match (before, rack) {
            (Some(n), _) => format!("Insert Plug-in before {n}"),
            (None, Some(_)) => "Insert Plug-in at the rack's end".into(),
            (None, None) => "Insert Plug-in at the end".into(),
        };
        let r = rack.map(str::to_string);
        let id = match rack { Some(rk) => format!("fx-insert-{rk}-{index}"), None => format!("fx-insert-{index}") };
        // A pick waiting in the browser for this place marks the gap.
        let marked = match &self.pick { Some(Pick::Insert(i, rr)) => *i == index && rr.as_deref() == rack, Some(Pick::Add) => rack.is_none() && index >= self.track(cx).map_or(0, |t| t.fx.len()), _ => false };
        // The marked gap's "+" is a picked box, in the accent (Leo 2026-12-10, "its line looks like a bug": a bare line
        // through a grey "+" read as a stray drag mark). Pressing it again stops the pick.
        let plus = crate::targets::mark(div().id(SharedString::from(id)), &said, "control").role(gpui::Role::Button).aria_label(said.clone())
            .flex().flex_none().items_center().justify_center().size(px(theme::H_CTL_SM)).rounded(px(theme::R1))
            .map(|d| if marked { d.bg(theme::c(theme::ACCENT)) } else { d.hover(|s| s.bg(theme::c(theme::FILL_3))) })
            .child(crate::kit::icon::glyph(crate::kit::icon::Icon::Plus, theme::ICON).text_color(theme::c(if marked { theme::ON_ACCENT } else { theme::FG_2 })))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |p, _, w, cx| { cx.stop_propagation(); p.open_picker(Pick::Insert(index, r.clone()), w, cx) }));
        gap_col(Some(crate::info::tip(plus, said).into_any_element()), meter, rack.is_none().then_some(theme::FILL_2_TWICE_SOLID), marked)
    }

    /// A gap with no "+" (Review, a Change with Claude chat): the same column, the meter in it.
    pub(super) fn plain_gap(meter: Option<gpui::AnyElement>) -> gpui::AnyElement { gap_col(None, meter, Some(theme::FILL_2_TWICE_SOLID), false) }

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
            // A pick waiting in the browser: "add", "insert 3" (before the chain's fourth), "swap".
            ("fx_pick", match &self.pick { Some(Pick::Add) => "add".into(), Some(Pick::Insert(i, r)) => match r { Some(r) => format!("insert {i} in {r}"), None => format!("insert {i}") }, Some(Pick::Swap(_)) => "swap".into(), None => String::new() }),
        ]
    }
}
