//! Track View's fixed column left of the cards (Leo 2026-12-05, pins on the Track View page): the track strip (pick 4b:
//! In / Out, Sends, Mix in three groups, values that drag and take typing, true minus signs). It stays put while the
//! cards scroll and hides from the Detail View's bar (pref `trackStrip`). The inserts list beside it was removed (Leo
//! 2026-12-07, "also remove inserts"). Also the "+" in each gap between cards (pick 15), which opens the picker for there.
use super::*;
use editor_core::mixer::values::{fmt_pan, fmt_vol, parse_pan, parse_vol};
use std::collections::HashMap;

/// The strip's state: shown or not, and its fields.
pub struct ChainUi {
    pub show_strip: bool,
    /// The strip's fields by what they set: "vol", "pan", "send:<return id>".
    fields: HashMap<String, Entity<TextField>>,
    /// What each field last showed from the song, so an edit elsewhere (Undo, the mixer) refreshes it.
    shown: HashMap<String, String>,
    track: Option<String>,
    /// Cards drawn with a foot this frame (scripts check slim cards: 0 while nothing plays).
    pub feet: usize,
    subs: Vec<Subscription>,
}

impl ChainUi {
    pub fn new() -> Self {
        ChainUi {
            show_strip: crate::prefs::get_bool("trackStrip") != Some(false),
            fields: HashMap::new(), shown: HashMap::new(), track: None, feet: 0, subs: vec![],
        }
    }
}

const LIST_W: f32 = theme::P_CHAIN_LIST;
/// The gap between cards (Leo 2026-12-07): as wide as the "+", which fills it with the meter under it; the panel's grey
/// shows through, never the page.
pub const GAP_W: f32 = theme::H_CTL_SM;

fn micro(s: impl Into<SharedString>) -> gpui::Div {
    div().text_size(px(theme::T_MICRO)).text_color(theme::c(theme::FG_3)).whitespace_nowrap().child(s.into())
}
fn column(id: &'static str) -> gpui::Stateful<gpui::Div> {
    // One panel with the cards (Leo 2026-12-07, "without white holes"): square, parted from the next by one dark hair.
    div().id(id).flex().flex_col().flex_none().w(px(LIST_W)).h_full().p(theme::sp(1.)).gap(px(theme::LINE_W))
        .bg(theme::c(theme::FILL_2)).border_r_1().border_color(crate::kit::line::edge_color()).overflow_y_scroll()
}
fn head(s: &'static str) -> gpui::Div {
    div().flex().flex_none().items_center().h(px(theme::H_CTL_SM)).px(theme::sp(1.)).child(micro(s))
}

impl DevicePanel {
    /// Pick 4b: the track strip.
    pub(super) fn strip_column(&mut self, t: &Track, window: &mut Window, cx: &mut Context<Self>) -> gpui::AnyElement {
        if self.chain.track.as_deref() != Some(t.id.as_str()) { self.chain.track = Some(t.id.clone()); self.chain.shown.clear(); }
        let song = self.doc.read(cx).song.clone();
        let name_of = |id: &str| song.returns.iter().chain(song.tracks.iter()).find(|x| x.id == id).map(|x| x.name.clone()).unwrap_or_else(|| id.to_string());
        let text = |k: &str, v: String| {
            div().flex().flex_none().items_center().gap(theme::sp(1.)).h(px(theme::H_CTL_SM)).px(theme::sp(1.)).text_size(px(theme::T_XS))
                .child(div().flex_none().w(theme::sp(12.)).text_color(theme::c(theme::FG_2)).child(k.to_string()))
                .child(div().flex_1().min_w_0().whitespace_nowrap().overflow_hidden().text_ellipsis().text_color(theme::c(theme::FG)).child(v))
        };
        let main = song.main.iter().any(|m| m.id == t.id);
        let input = t.input.clone().unwrap_or_else(|| if t.midi { "All MIDI".into() } else { "None".into() });
        let out = t.out.as_ref().map(|o| name_of(o)).unwrap_or_else(|| if main { "Speakers".into() } else { "Main".into() });
        let mut col = column("fx-strip").child(head("In / Out"));
        if !main { col = col.child(text("In", input)); }
        col = col.child(text("Out", out));
        if !t.sends.is_empty() {
            col = col.child(head("Sends"));
            for (ret, (db, _)) in t.sends.iter() {
                let f = self.strip_field(&format!("send:{ret}"), fmt_vol(*db), window, cx);
                col = col.child(self.field_row(&name_of(ret), f, Some(editor_core::mixer::values::db_to_pos(*db) as f32)));
            }
        }
        col = col.child(head("Mix"));
        let vol = self.strip_field("vol", fmt_vol(t.volume_db), window, cx);
        col = col.child(self.field_row("Volume", vol, Some(editor_core::mixer::values::db_to_pos(t.volume_db) as f32)));
        if !main {
            let pan = self.strip_field("pan", fmt_pan(t.pan), window, cx);
            col = col.child(self.field_row("Pan", pan, None));
        }
        col.into_any_element()
    }

    fn field_row(&self, label: &str, f: Entity<TextField>, bar: Option<f32>) -> gpui::Div {
        let mut r = div().flex().flex_none().items_center().gap(theme::sp(1.)).h(px(theme::H_CTL_SM)).px(theme::sp(1.)).text_size(px(theme::T_XS))
            .child(div().flex_none().w(theme::sp(12.)).whitespace_nowrap().overflow_hidden().text_ellipsis().text_color(theme::c(theme::FG_2)).child(label.to_string()));
        r = match bar {
            Some(v) => r.child(div().flex_1().h(theme::sp(1.)).rounded(px(theme::R1)).bg(theme::c(theme::FILL_3))
                .child(div().h_full().w(gpui::relative(v.clamp(0.0, 1.0))).rounded(px(theme::R1)).bg(theme::c(theme::FG_3)))),
            None => r.child(div().flex_1()),
        };
        r.child(crate::targets::mark(div().id(SharedString::from(format!("fx-strip-{label}"))), &format!("{label} value"), "control").flex_none().w(px(theme::P_NUM)).child(f))
    }

    /// The strip's field for `id`, made once, its text the song's unless it is being typed in.
    fn strip_field(&mut self, id: &str, now: String, window: &mut Window, cx: &mut Context<Self>) -> Entity<TextField> {
        let f = match self.chain.fields.get(id) {
            Some(f) => f.clone(),
            None => {
                let doc = self.doc.clone();
                let f = cx.new(|cx| { let mut t = TextField::number(cx).light().sm(); crate::panels::state::Doc::drag_writes(&doc, &mut t); t });
                let k = id.to_string();
                self.chain.subs.push(cx.subscribe(&f, move |p: &mut Self, _, ev: &FieldEvent, cx| match ev {
                    FieldEvent::Submit(s) => { p.strip_typed(&k, s.trim(), cx); p.chain.shown.remove(&k); cx.notify(); }
                    FieldEvent::Cancel => { p.chain.shown.remove(&k); cx.notify(); }
                    FieldEvent::Changed(_) => {}
                }));
                self.chain.fields.insert(id.to_string(), f.clone());
                f
            }
        };
        if self.chain.shown.get(id) != Some(&now) && !f.read(cx).focus_handle_is(window, cx) {
            let n = now.clone();
            f.update(cx, |x, cx| x.set_text(n, cx));
            self.chain.shown.insert(id.to_string(), now);
        }
        f
    }

    /// A strip value typed or dragged: one Undo step (a drag joins its steps into one).
    pub(super) fn strip_typed(&mut self, id: &str, s: &str, cx: &mut Context<Self>) {
        if id == "vol" {
            let Some(v) = parse_vol(s) else { return };
            self.write("Volume", cx, |e, t| e.set_track(t, project::edit::TrackFields { volume_db: Some(v), ..Default::default() }));
        } else if id == "pan" {
            let Some(v) = parse_pan(s) else { return };
            self.write("Pan", cx, |e, t| e.set_track(t, project::edit::TrackFields { pan: Some(v), ..Default::default() }));
        } else if let Some(ret) = id.strip_prefix("send:") {
            let Some(v) = parse_vol(s) else { return };
            let pre = self.track(cx).and_then(|t| t.sends.get(ret).map(|x| x.1)).unwrap_or(false);
            let r = ret.to_string();
            self.write("Send Level", cx, move |e, t| e.set_send(t, &r, v, pre));
        }
    }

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
        // The gap itself (Leo 2026-12-07, "stitched with +"): the "+" on top, the meter between the two plug-ins under it.
        div().flex().flex_col().flex_none().items_center().w(px(GAP_W)).h_full()
            .child(crate::info::tip(plus, said))
            .children(meter.map(|m| div().flex().flex_1().min_h_0().child(m)))
            .into_any_element()
    }

    /// A gap with no "+" (Review, a Change with Claude chat): the same column, the meter in it.
    pub(super) fn plain_gap(meter: Option<gpui::AnyElement>) -> gpui::AnyElement {
        div().flex().flex_col().flex_none().items_center().w(px(GAP_W)).h_full().pt(px(theme::H_CTL_SM))
            .children(meter.map(|m| div().flex().flex_1().min_h_0().child(m))).into_any_element()
    }

    /// Scripts: what Track View shows (Shell::glance).
    pub fn glance(&self, cx: &gpui::App) -> Vec<(&'static str, String)> {
        let t = self.track(cx);
        let names = |f: &dyn Fn(&FxSlot) -> bool| t.as_ref().map_or(String::new(), |t| {
            let mut v: Vec<&FxSlot> = t.fx.iter().filter(|s| f(s)).collect();
            v.sort_by(|a, b| a.pos.partial_cmp(&b.pos).unwrap_or(std::cmp::Ordering::Equal));
            v.iter().map(|s| shown_name(s)).collect::<Vec<_>>().join(", ")
        });
        let yes = |b: bool| if b { "yes" } else { "no" }.to_string();
        vec![
            ("fx_view", self.view.code().to_string()),
            ("fx_order", names(&|_| true)),
            ("fx_bypassed", names(&|s| s.bypass)),
            ("fx_feet", self.chain.feet.to_string()),
            ("fx_selected", self.sel.len().to_string()),
            // The picker open in place of Add Plug-in: "add", "insert 3" (before the chain's fourth), "swap".
            ("fx_pick", match &self.pick { Some(Pick::Add) => "add".into(), Some(Pick::Insert(i)) => format!("insert {i}"), Some(Pick::Swap(_)) => "swap".into(), None => String::new() }),
            ("track_strip", yes(self.chain.show_strip)),
        ]
    }

    /// The bar's Strip switch.
    pub fn set_strip(&mut self, strip: bool, cx: &mut Context<Self>) {
        self.chain.show_strip = strip;
        crate::prefs::set("trackStrip", strip.into());
        cx.notify();
    }
    pub fn strip_shown(&self) -> bool { self.chain.show_strip }
}
