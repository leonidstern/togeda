//! Track View's two fixed columns left of the cards (Leo 2026-12-05, pins on the Track View page): the inserts list
//! (pick 2: every plug-in one row in play order, Pro Tools' insert letters, its switch, delay and output level; a
//! row's switch turns off every picked row with it, a row drags to another place, a click picks its card and brings it
//! into view) and the track strip (pick 4b: In / Out, Sends, Mix in three groups, values that drag and take typing,
//! true minus signs). Both stay put while the cards scroll; each hides from the Detail View's bar (prefs
//! `trackInserts`, `trackStrip`). Also the "+" in each gap between cards (pick 15), which opens the picker for there.
use super::*;
use editor_core::mixer::values::{fmt_pan, fmt_vol, parse_pan, parse_vol};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

/// The columns' state: shown or not, and the strip's fields.
pub struct ChainUi {
    pub show_inserts: bool,
    pub show_strip: bool,
    /// The strip's fields by what they set: "vol", "pan", "send:<return id>".
    fields: HashMap<String, Entity<TextField>>,
    /// What each field last showed from the song, so an edit elsewhere (Undo, the mixer) refreshes it.
    shown: HashMap<String, String>,
    track: Option<String>,
    /// Where each card was last drawn (window x), so a click on its row can bring it into view.
    pub unit_x: Rc<RefCell<HashMap<String, f32>>>,
    /// Cards drawn with a foot this frame (scripts check slim cards: 0 while nothing plays).
    pub feet: usize,
    subs: Vec<Subscription>,
}

impl ChainUi {
    pub fn new() -> Self {
        ChainUi {
            show_inserts: crate::prefs::get_bool("trackInserts") != Some(false),
            show_strip: crate::prefs::get_bool("trackStrip") != Some(false),
            fields: HashMap::new(), shown: HashMap::new(), track: None, unit_x: Default::default(), feet: 0, subs: vec![],
        }
    }
}

/// An insert's letter, as Pro Tools names its slots: A to Z, then round again.
pub fn letter(i: usize) -> String { char::from(b'A' + (i % 26) as u8).to_string() }

/// The rows a press on `row`'s switch turns: every picked row when `row` is one of several picked, else just `row`.
pub fn bypass_targets(sel: &[String], row: &str) -> Vec<String> {
    if sel.len() > 1 && sel.iter().any(|s| s == row) { sel.to_vec() } else { vec![row.to_string()] }
}

/// A row's output level as the list says it: whole dB with a true minus, nothing under −60.
pub fn fmt_level(db: f32) -> String {
    if db <= -60.0 { return String::new(); }
    let n = db.round() as i64;
    if n < 0 { format!("\u{2212}{}", -n) } else if n > 0 { format!("+{n}") } else { "0".into() }
}

/// One row of the list: a plug-in, or a rack and then its plug-ins one step in.
#[derive(Clone, Debug, PartialEq)]
pub struct Row { pub unit: String, pub name: String, pub on: bool, pub inner: bool }

/// The list's rows in play order.
pub fn rows(t: &Track) -> Vec<Row> {
    let mut v = vec![];
    for c in cards(t) {
        match &c {
            Card::Slot { key, .. } => v.push(Row { unit: key.clone(), name: t.fx.iter().find(|s| &s.key == key).map(shown_name).unwrap_or_default(), on: c.on(), inner: false }),
            Card::Rack { name, inner, .. } => {
                v.push(Row { unit: c.unit(), name: name.clone(), on: c.on(), inner: false });
                for (k, n, on) in inner { v.push(Row { unit: k.clone(), name: n.clone(), on: *on, inner: true }); }
            }
        }
    }
    v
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
    /// A slot's delay in samples while it plays (0 off, asleep or not loaded).
    fn slot_delay(&self, track: &str, key: &str, cx: &gpui::App) -> f64 {
        if let Some(sh) = &self.shown { return sh.slot(track, key).filter(|x| x.status == "ok").and_then(|x| x.latency).unwrap_or(0.0); }
        let Some(live) = self.live.as_ref().and_then(|f| f(cx)) else { return 0.0 };
        let c = live.chains.lock().unwrap();
        c.slot(track, key).filter(|x| x.status == "ok").and_then(|x| x.latency).unwrap_or(0.0)
    }

    /// Pick 2: the inserts list.
    pub(super) fn inserts_column(&mut self, t: &Track, cx: &mut Context<Self>) -> gpui::AnyElement {
        let rows = rows(t);
        let mut col = column("fx-inserts").child(
            div().flex().flex_none().items_center().gap(theme::sp(1.)).h(px(theme::H_CTL_SM)).px(theme::sp(1.))
                .child(div().flex_1().child(micro("Inserts"))).child(div().w(theme::sp(9.)).child(micro("Delay"))).child(div().w(theme::sp(6.)).child(micro("Out"))));
        let mut total = 0.0;
        let mut n = 0;
        for r in rows.iter() {
            let delay = if r.unit.starts_with("rack:") { 0.0 } else { self.slot_delay(&t.id, &r.unit, cx) };
            if r.on { total += delay; }
            let level = (!r.unit.starts_with("rack:")).then(|| self.level_of(&t.id, &r.unit, false, cx)).flatten();
            let l = if r.inner { String::new() } else { n += 1; letter(n - 1) };
            col = col.child(self.insert_row(t, r, l, delay, level, cx));
        }
        if rows.is_empty() { col = col.child(div().px(theme::sp(1.)).text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_3)).child("No plug-ins yet.")); }
        let count = t.fx.len();
        let foot = format!("{count} plug-in{}{}", if count == 1 { "" } else { "s" }, if total > 0.0 { format!(" \u{b7} {}", fmt_latency(total)) } else { String::new() });
        col.child(div().flex_1()).child(div().flex().flex_none().items_center().h(px(theme::H_CTL_SM)).px(theme::sp(1.)).child(micro(foot)))
            .into_any_element()
    }

    fn insert_row(&mut self, t: &Track, r: &Row, l: String, delay: f64, level: Option<f32>, cx: &mut Context<Self>) -> gpui::AnyElement {
        let picked = self.sel.contains(&r.unit);
        let (u1, u2, u3, u4) = (r.unit.clone(), r.unit.clone(), r.unit.clone(), r.unit.clone());
        let lv = level.map(fmt_level).unwrap_or_default();
        let lc = match level { Some(d) if d > 0.0 => theme::DANGER, Some(d) if d > -6.0 => theme::WARNING, _ => theme::FG_2 };
        let drag = FxDrag { track: t.id.clone(), unit: r.unit.clone(), name: r.name.clone() };
        let said = format!("Turn {} {}", if r.on { "Off" } else { "On" }, r.name);
        let power = crate::targets::mark(div().id(SharedString::from(format!("fx-row-on-{}", r.unit))), &said, "control").role(gpui::Role::Button)
            .aria_label(said.clone())
            .flex().flex_none().items_center().justify_center().size(px(theme::H_CTL_SM)).cursor_pointer()
            .child(crate::kit::icon::glyph(crate::kit::icon::Icon::Power, theme::ICON).text_color(theme::c(if r.on { theme::ACCENT } else { theme::FG_3 })))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |p, _, _, cx| { cx.stop_propagation(); p.bypass_rows(&u1, cx) }));
        crate::targets::mark(div().id(SharedString::from(format!("fx-row-{}", r.unit))), &format!("Insert {}", r.name), "control").role(gpui::Role::ListItem).aria_label(r.name.clone())
            .flex().flex_none().items_center().gap(theme::sp(1.)).h(px(theme::H_CTL_SM)).pr(theme::sp(1.)).rounded(px(theme::R1))
            .when(r.inner, |d| d.pl(theme::sp(3.)))
            .bg(theme::c(if picked { theme::ACCENT_PICK } else { theme::FILL_2 }))
            .when(!picked, |d| d.hover(|s| s.bg(theme::c(theme::FILL_3))))
            .text_size(px(theme::T_XS)).text_color(theme::c(if r.on { theme::FG } else { theme::FG_3 }))
            .on_drag(drag, |d: &FxDrag, _, _, cx| cx.new(|_| DragGhost(d.name.clone())))
            .drag_over::<FxDrag>(|s, _, _, _| s.border_t_1().border_color(theme::c(theme::ACCENT)))
            .on_drop(cx.listener(move |p, d: &FxDrag, w, cx| p.dropped(d, Some(u2.clone()), w.modifiers().alt, cx)))
            .on_mouse_down(MouseButton::Left, cx.listener(move |p, ev: &MouseDownEvent, w, cx| {
                p.select(&u3, ev.modifiers.shift || ev.modifiers.platform, w, cx);
                p.reveal_unit(&u3, cx);
            }))
            .on_mouse_down(MouseButton::Right, cx.listener(move |p, ev: &MouseDownEvent, _, cx| {
                cx.stop_propagation();
                p.menu = Some((u4.clone(), (f32::from(ev.position.x), f32::from(ev.position.y))));
                cx.notify();
            }))
            .child(div().flex_none().w(theme::sp(2.5)).text_color(theme::c(theme::FG_3)).child(l))
            .child(power)
            .child(div().flex_1().min_w_0().whitespace_nowrap().overflow_hidden().text_ellipsis().child(r.name.clone()))
            .child(div().flex_none().w(theme::sp(9.)).text_color(theme::c(theme::FG_3)).whitespace_nowrap().child(if delay > 0.0 { format!("{delay:.0}") } else { String::new() }))
            .child(div().flex_none().w(theme::sp(6.)).text_color(theme::c(lc)).child(lv))
            .into_any_element()
    }

    /// A row's switch: that row, or every picked row with it, on or off as one Undo step (all go the way this one goes).
    pub(super) fn bypass_rows(&mut self, unit: &str, cx: &mut Context<Self>) {
        let Some(t) = self.track(cx) else { return };
        let rows = rows(&t);
        let Some(row) = rows.iter().find(|r| r.unit == unit) else { return };
        let off = row.on;
        let units: Vec<String> = bypass_targets(&self.sel, unit).into_iter().filter(|u| rows.iter().any(|r| &r.unit == u)).collect();
        let what = if units.len() > 1 { format!("Turn {} {} Plug-ins", if off { "Off" } else { "On" }, units.len()) } else { format!("Turn {} {}", if off { "Off" } else { "On" }, row.name) };
        self.write(&what, cx, move |e, tid| for u in &units {
            match u.strip_prefix("rack:") {
                Some(r) => e.set_rack(tid, r, RackFields { bypass: Some(off), ..Default::default() }),
                None => e.set_fx_bypass(tid, u, off),
            }
        });
    }

    /// Scrolls the cards so `unit`'s card shows, with the "+" before it.
    pub(super) fn reveal_unit(&mut self, unit: &str, cx: &mut Context<Self>) {
        let Some(x) = self.chain.unit_x.borrow().get(unit).copied() else { return };
        let b = self.scroll.bounds();
        let off = self.scroll.offset();
        let left = f32::from(b.origin.x);
        let right = left + f32::from(b.size.width);
        let w = self.chain.unit_x.borrow().get(&format!("{unit}#w")).copied().unwrap_or(0.0);
        if x >= left && x + w <= right { return; }
        let content = x - left - f32::from(off.x);
        let max = f32::from(self.scroll.max_offset().x);
        let to = (content - f32::from(theme::sp(8.))).clamp(0.0, max.max(0.0)); // its "+" before it shows too
        self.scroll.set_offset(point(-px(to), off.y));
        cx.notify();
    }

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
            ("track_inserts", yes(self.chain.show_inserts)),
            ("track_strip", yes(self.chain.show_strip)),
        ]
    }

    /// The bar's Inserts and Strip switches.
    pub fn set_columns(&mut self, inserts: Option<bool>, strip: Option<bool>, cx: &mut Context<Self>) {
        if let Some(v) = inserts { self.chain.show_inserts = v; crate::prefs::set("trackInserts", v.into()); }
        if let Some(v) = strip { self.chain.show_strip = v; crate::prefs::set("trackStrip", v.into()); }
        cx.notify();
    }
    pub fn columns(&self) -> (bool, bool) { (self.chain.show_inserts, self.chain.show_strip) }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn letters_run_a_to_z_then_round() {
        assert_eq!(letter(0), "A");
        assert_eq!(letter(9), "J");
        assert_eq!(letter(26), "A");
    }
    #[test]
    fn a_switch_on_a_picked_row_turns_every_picked_row() {
        let sel = vec!["a".to_string(), "b".to_string(), "c".to_string()];
        assert_eq!(bypass_targets(&sel, "b"), sel);
        assert_eq!(bypass_targets(&sel, "d"), vec!["d".to_string()], "a row not picked turns alone");
        assert_eq!(bypass_targets(&sel[..1], "a"), vec!["a".to_string()]);
    }
    #[test]
    fn levels_read_whole_db_with_a_true_minus() {
        assert_eq!(fmt_level(-12.4), "\u{2212}12");
        assert_eq!(fmt_level(1.6), "+2");
        assert_eq!(fmt_level(0.2), "0");
        assert_eq!(fmt_level(-80.0), "");
    }
}
