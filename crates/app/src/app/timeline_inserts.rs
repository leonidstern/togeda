//! What the track headers carry besides the knobs (web ui/Headers.tsx, ui/Inserts.tsx): the "+ Audio" and "+ MIDI"
//! buttons in the corner above them, and each track's inserts, one per line right of the knobs. A click on an insert
//! selects the track (the device chain follows the selected track); the square at its left turns a plug-in on or off.
//! Each line says its latency (or why it isn't running), a drag moves it in its chain or onto another track (Option
//! copies), the right-click menu is the card's, and the "+" under them opens the plug-in picker.
use super::draw::{hex, text, text_width};
use super::{Timeline, HEADER_W, RULER_H};
use crate::inserts::{self, Add};
use crate::kit::theme::{self, T_MICRO, T_XS};
use gpui::{px, quad, transparent_black, App, BorderStyle, Context, Corners, Edges, Window};

type R = (f32, f32, f32, f32);
/// What an insert menu's item does to the timeline.
type MenuAct = Box<dyn Fn(&mut Timeline, &mut Context<Timeline>)>;
fn rect(r: R) -> gpui::Bounds<gpui::Pixels> { gpui::Bounds { origin: gpui::point(px(r.0), px(r.1)), size: gpui::size(px(r.2), px(r.3)) } }
fn boxed(window: &mut Window, r: R, color: impl theme::Tok, small: bool) {
    let c = if small { Corners::all(px(theme::R1)) } else { Corners::all(px(theme::R2)) };
    window.paint_quad(quad(rect(r), c, hex(color), Edges::default(), transparent_black(), BorderStyle::default()));
}

/// The corner's buttons and the track count under them, in the corner whose top-left is (ox, oy).
pub(in crate::app) fn paint_corner(window: &mut Window, cx: &mut App, tracks: usize, ox: f32, oy: f32) {
    for (i, (_, label)) in inserts::ADD.iter().enumerate() {
        let r = inserts::add_rect(ox, oy, i);
        boxed(window, r, theme::FILL_3_SOLID, false);
        let w = text_width(window, label, T_XS);
        text(window, cx, label, r.0 + (r.2 - w) / 2.0, r.1 + (r.3 - T_XS) / 2.0 - 2.0, T_XS, hex(theme::FG));
    }
    let n = format!("{tracks} track{}", if tracks == 1 { "" } else { "s" });
    text(window, cx, &n, ox + inserts::ADD_X, oy + inserts::ADD_Y + inserts::ADD_H + 6.0, T_XS, hex(theme::FG_3));
}

/// A track's insert lines in the header whose top-left is (ox, y), one per line with the full name; a plug-in that is
/// off is dimmed, its square an outline. Its latency, a rack's plug-in count or a status word sits at the line's right
/// end; the "+" line closes the list. `drop` is where a dragged insert would go (a 1 px line, as the web's).
pub(in crate::app) fn paint_inserts(window: &mut Window, cx: &mut App, lines: &[inserts::Line], track_off: bool, ox: f32, y: f32, drop: Option<usize>) {
    for (i, l) in lines.iter().enumerate() {
        let r = inserts::rect(ox, y, i);
        if l.plus {
            boxed(window, r, theme::FILL_2, true);
            text(window, cx, "+", r.0 + 6.0, r.1 + (r.3 - T_XS) / 2.0 - 2.0, T_XS, hex(theme::FG_3));
            continue;
        }
        boxed(window, r, theme::PAGE, true);
        let dim = l.off || track_off;
        let s = (r.0 + 4.0, r.1 + (r.3 - inserts::SQUARE) / 2.0, inserts::SQUARE, inserts::SQUARE);
        if l.warn {
            boxed(window, s, theme::WARNING, true);
        } else if dim {
            boxed(window, s, theme::FG_3, true);
            boxed(window, (s.0 + 1.0, s.1 + 1.0, s.2 - 2.0, s.3 - 2.0), theme::PAGE, true);
        } else {
            boxed(window, s, theme::ACCENT, true);
        }
        // The tag at the right end: latency, a rack's count, or why it isn't running.
        let tag_w = match &l.tag {
            Some(tag) => {
                let w = text_width(window, tag, T_MICRO);
                text(window, cx, tag, r.0 + r.2 - 4.0 - w, r.1 + (r.3 - T_MICRO) / 2.0 - 2.0, T_MICRO, hex(if l.warn { theme::WARNING } else { theme::FG_3 }));
                w + 6.0
            }
            None => 0.0,
        };
        // The full name; only one wider than the line (about 35 letters) is cut, at a char, with an ellipsis.
        let room = r.2 - inserts::NAME_X - 4.0 - tag_w;
        let mut name = l.name.clone();
        if text_width(window, &name, T_XS) > room {
            while name.chars().count() > 1 && text_width(window, &format!("{name}…"), T_XS) > room { name.pop(); }
            name.push('…');
        }
        text(window, cx, &name, r.0 + inserts::NAME_X, r.1 + (r.3 - T_XS) / 2.0 - 2.0, T_XS, hex(if dim { theme::FG_3 } else { theme::FG }));
    }
    if let Some(p) = drop { paint_drop(window, ox, y, p); }
}

/// Where a dragged insert would land in the header whose top-left is (ox, y): a 1 px accent line.
pub(in crate::app) fn paint_drop(window: &mut Window, ox: f32, y: f32, place: usize) {
    // Above the first line it sits a little higher, clear of the row's bottom edge when the header has no inserts.
    boxed(window, (ox + inserts::X, y + if place == 0 { inserts::Y0 - 3.0 } else { inserts::place_line_y(place) }, inserts::W, 1.0), theme::ACCENT, true);
}

/// An insert line pressed (it may be dragged): its track, unit, name, and where the press was.
pub(in crate::app) struct InsDrag { pub track: String, pub unit: String, pub name: String, pub x0: f32, pub y0: f32, pub moved: bool }

/// Where a dragged insert or plug-in would drop: the track, its key in the overlay (Main's is `MAIN_ID`), and the place
/// among its inserts.
#[derive(Clone, Debug, PartialEq)]
pub(in crate::app) struct InsOver { pub track: String, pub key: String, pub place: usize }

impl Timeline {
    /// Each track's insert lines for the overlay (only tracks that have plug-ins); Main's under `MAIN_ID`. Each line
    /// says what the app reports of its plug-in (latency, or why it isn't running).
    pub(super) fn inserts_ov(&self, cx: &App) -> std::collections::HashMap<String, Vec<inserts::Line>> {
        let Some(doc) = &self.doc else { return Default::default() };
        let song = &doc.read(cx).song;
        let live = self.live();
        let chains = live.as_ref().map(|l| l.chains.lock().unwrap());
        let lines = |t: &project::types::Track| {
            let mut v = inserts::lines(t);
            if let Some(c) = &chains {
                for l in v.iter_mut().filter(|l| !l.rack && !l.plus) {
                    l.report(c.slot(&t.id, &l.unit).map(|s| (s.status.as_str(), s.latency.unwrap_or(0.0))));
                }
            }
            v
        };
        let main = song.main.iter().map(|t| (crate::mixer::MAIN_ID.to_string(), lines(t)));
        song.tracks.iter().map(|t| (t.id.clone(), lines(t))).chain(main).filter(|(_, l)| !l.is_empty()).collect()
    }

    /// The corner's buttons: a new audio or MIDI track after the selected one (as the right-click menu's items do).
    pub(super) fn corner_down(&mut self, x: f32, y: f32, cx: &mut Context<Self>) -> bool {
        if self.doc.is_none() || y >= RULER_H || x >= HEADER_W { return false; }
        let Some(a) = inserts::add_at(x, y) else { return false };
        if a != Add::Video { self.new_track(a == Add::Midi, cx); }
        true
    }

    /// The info bar's words for the corner's buttons.
    pub(super) fn corner_words(&self, x: f32, y: f32) -> Option<String> {
        inserts::add_at(x, y).map(|a| inserts::add_words(a).to_string())
    }

    /// The insert line under (x, y) in the header of `id` whose top is `top`: the track, the lines, which one, and
    /// whether it is the square.
    fn insert_in(&self, x: f32, y: f32, id: &str, top: f32, cx: &App) -> Option<(String, Vec<inserts::Line>, usize, bool)> {
        let song = self.doc.as_ref()?.read(cx).song.clone();
        let t = song.tracks.iter().chain(&song.main).find(|t| t.id == id)?;
        let lines = inserts::lines(t);
        let (i, square) = inserts::hit(x, y - top, lines.len())?;
        Some((id.to_string(), lines, i, square))
    }
    fn insert_at(&self, x: f32, y: f32, row: usize, cx: &App) -> Option<(String, Vec<inserts::Line>, usize, bool)> {
        let id = self.data.project.tracks.get(row)?.id.clone();
        self.insert_in(x, y, &id, self.row_top(row), cx)
    }
    /// The insert line on Main's header.
    fn main_insert_at(&self, x: f32, y: f32, cx: &App) -> Option<(String, Vec<inserts::Line>, usize, bool)> {
        let id = self.doc.as_ref()?.read(cx).song.main.as_ref()?.id.clone();
        self.insert_in(x, y, &id, self.main_top() + self.view.top(), cx)
    }

    /// A press on an insert: the track is selected (its devices show in the device chain); the square of a plug-in
    /// turns it on or off.
    pub(super) fn inserts_down(&mut self, x: f32, y: f32, cx: &mut Context<Self>) -> bool {
        let Some(row) = self.track_row(y) else { return false };
        let Some(hit) = self.insert_at(x, y, row, cx) else { return false };
        self.insert_press(hit, x, y, cx);
        true
    }
    /// The same on Main's header.
    pub(super) fn main_inserts_down(&mut self, x: f32, y: f32, cx: &mut Context<Self>) -> bool {
        let Some(hit) = self.main_insert_at(x, y, cx) else { return false };
        self.insert_press(hit, x, y, cx);
        true
    }
    fn insert_press(&mut self, (id, lines, i, square): (String, Vec<inserts::Line>, usize, bool), x: f32, y: f32, cx: &mut Context<Self>) {
        if let Some(doc) = self.doc.clone() { let t = id.clone(); doc.update(cx, |d, cx| d.select_track(Some(t), cx)); }
        let l = &lines[i];
        if l.plus {
            // The "+": the device chain's picker, adding at the end of this track's chain.
            if let Some(doc) = self.doc.clone() { doc.update(cx, |_, cx| cx.emit(crate::panels::DocEvent::PickPlugin(None))); }
            return;
        }
        let key = l.unit.clone();
        if square && !l.rack {
            let off = l.off;
            self.write(if off { "Turn Insert On" } else { "Turn Insert Off" }, cx, |e| e.set_fx_bypass(&id, &key, !off));
            return;
        }
        // The name: it may be dragged to another place or track.
        self.ins_drag = Some(InsDrag { track: id, unit: key, name: l.name.clone(), x0: x, y0: y, moved: false });
    }

    /// The info bar's words for an insert line.
    pub(super) fn insert_words(&self, x: f32, y: f32, row: usize, cx: &App) -> Option<String> {
        Self::insert_say(self.insert_at(x, y, row, cx)?)
    }
    /// The info bar's words for an insert line on Main's header.
    pub(super) fn main_insert_words(&self, x: f32, y: f32, cx: &App) -> Option<String> {
        Self::insert_say(self.main_insert_at(x, y, cx)?)
    }
    fn insert_say((_, lines, i, square): (String, Vec<inserts::Line>, usize, bool)) -> Option<String> {
        let l = &lines[i];
        if l.plus { return Some("Add a plug-in at the end of this track's chain".into()); }
        let tag = match (&l.tag, l.warn, l.rack) {
            (Some(t), true, _) => format!(" ({t})"),
            (Some(t), false, false) => format!(" (latency {t})"),
            (Some(t), false, true) => format!(" ({t} plug-in{})", if t == "1" { "" } else { "s" }),
            _ => String::new(),
        };
        Some(if square && !l.rack {
            format!("{}{tag}: click the square to turn it {} · click the name to select the track and its devices", l.name, if l.off { "on" } else { "off" })
        } else {
            format!("{}{tag}: click to select the track and its devices · drag to move it, onto another track too; Option-drag copies · right-click for more", l.name)
        })
    }

    /// The header under (x, y) a dragged insert or plug-in would drop on, and the place among its inserts. A VCA has no
    /// plug-ins.
    pub(super) fn ins_target(&self, x: f32, y: f32, cx: &App) -> Option<InsOver> {
        if x < 0.0 || x >= HEADER_W || y < self.view.top() { return None; }
        let song = self.doc.as_ref()?.read(cx).song.clone();
        let (t, key, top) = if self.in_main(y) {
            let m = song.main.as_ref()?;
            (m.clone(), crate::mixer::MAIN_ID.to_string(), self.main_top() + self.view.top())
        } else {
            let row = self.track_row(y)?;
            let id = &self.data.project.tracks.get(row)?.id;
            let t = song.tracks.iter().find(|t| &t.id == id)?;
            (t.clone(), t.id.clone(), self.row_top(row))
        };
        if t.vca { return None; }
        let n = inserts::units(&t).len();
        Some(InsOver { track: t.id.clone(), key, place: inserts::place_at(y - top, n) })
    }

    /// A pressed insert moved: past 3 px it is a drag, and the place under the pointer shows.
    pub(super) fn ins_move(&mut self, x: f32, y: f32, cx: &mut Context<Self>) {
        let Some(d) = &mut self.ins_drag else { return };
        if !d.moved && (x - d.x0).abs().max((y - d.y0).abs()) < 3.0 { return; }
        d.moved = true;
        let at = self.ins_target(x, y, cx);
        if at != self.ins_over { self.ins_over = at; cx.notify(); }
    }
    /// The pressed insert let go: dropped where its line showed (Option copies).
    pub(super) fn ins_up(&mut self, alt: bool, cx: &mut Context<Self>) {
        let over = self.ins_over.take();
        let Some(d) = self.ins_drag.take() else { return };
        if !d.moved { return; }
        if let Some(o) = over { self.drop_unit(&d.track, &d.unit, &d.name, &o, alt, cx); }
        cx.notify();
    }

    /// An insert (or a card from the device chain) dropped at `to`: it moves within its chain, moves to another track,
    /// or (Option) is copied there with its settings. One named step.
    pub(super) fn drop_unit(&mut self, from: &str, unit: &str, name: &str, to: &InsOver, alt: bool, cx: &mut Context<Self>) {
        let Some(song) = self.doc.as_ref().map(|d| d.read(cx).song.clone()) else { return };
        let Some(t) = song.tracks.iter().chain(&song.main).find(|t| t.id == to.track) else { return };
        let at = inserts::chain_index(t, to.place);
        let (to_id, unit_s) = (to.track.clone(), unit.to_string());
        match inserts::drop_kind(from, &to.track, alt) {
            inserts::Drop::Within => {
                let i = inserts::within_index(t, unit, at);
                self.write(&format!("Move {name}"), cx, |e| e.place_unit(&to_id, &unit_s, i));
            }
            kind => {
                let refused = song.tracks.iter().chain(&song.returns).chain(&song.main).find(|x| x.id == from).and_then(|f| inserts::refused(f, unit, t));
                if let Some(why) = refused { return self.status(why); }
                let from = from.to_string();
                let what = if kind == inserts::Drop::Copy { format!("Copy {name}") } else { format!("Move {name}") };
                self.write(&what, cx, |e| e.copy_unit_to(&from, &unit_s, &to_id, at, kind == inserts::Drop::Move));
            }
        }
        if let Some(doc) = self.doc.clone() { doc.update(cx, |d, cx| d.select_track(Some(to.track.clone()), cx)); }
    }

    /// A card from the device chain dragged over the timeline: where it would drop.
    pub(super) fn card_over(&mut self, pos: gpui::Point<gpui::Pixels>, inside: bool, cx: &mut Context<Self>) {
        let (ox, oy, _, _) = self.area.get();
        let at = if inside { self.ins_target(f32::from(pos.x) - ox, f32::from(pos.y) - oy, cx) } else { None };
        if at != self.ins_over { self.ins_over = at; cx.notify(); }
    }
    /// A card from the device chain dropped on a track header.
    pub(super) fn card_dropped(&mut self, d: &crate::panels::devices::FxDrag, pos: gpui::Point<gpui::Pixels>, alt: bool, cx: &mut Context<Self>) {
        self.ins_over = None;
        let (ox, oy, _, _) = self.area.get();
        let Some(to) = self.ins_target(f32::from(pos.x) - ox, f32::from(pos.y) - oy, cx) else { cx.notify(); return };
        self.drop_unit(&d.track, &d.unit, &d.name, &to, alt, cx);
        cx.notify();
    }
    /// A plug-in from the browser dropped on a track header: that track gets it there (the device chain adds it).
    pub(super) fn plugin_dropped(&mut self, d: &crate::panels::devices::PluginDrag, pos: gpui::Point<gpui::Pixels>, cx: &mut Context<Self>) {
        self.ins_over = None;
        let (ox, oy, _, _) = self.area.get();
        let Some(to) = self.ins_target(f32::from(pos.x) - ox, f32::from(pos.y) - oy, cx) else { cx.notify(); return };
        let Some(doc) = self.doc.clone() else { return };
        let Some(t) = doc.read(cx).song.tracks.iter().chain(&doc.read(cx).song.main).find(|t| t.id == to.track).cloned() else { return };
        let index = inserts::chain_index(&t, to.place);
        let id = d.id.clone();
        doc.update(cx, |d, cx| { d.select_track(Some(to.track.clone()), cx); cx.emit(crate::panels::DocEvent::AddPlugin { id, index }); });
        cx.notify();
    }

    /// The insert under a right press (x, y), on a track's header or Main's: its track and unit.
    pub(super) fn insert_for_menu(&self, x: f32, y: f32, cx: &App) -> Option<(String, String)> {
        if x >= HEADER_W { return None; }
        let (id, lines, i, _) = if self.in_main(y) { self.main_insert_at(x, y, cx)? } else { self.insert_at(x, y, self.track_row(y)?, cx)? };
        let l = &lines[i];
        (!l.plus).then(|| (id, l.unit.clone()))
    }

    /// An insert's right-click menu (web main.tsx fxMenu, as the header's): Show Plug-in Window, Turn On/Off, Swap…,
    /// Show in Track View, Fold, Move Left/Right, Group/Ungroup, Delete. Each is one named step.
    pub(super) fn insert_menu(&self, track: &str, unit: &str, cx: &mut Context<Self>) -> Vec<crate::kit::menu::MenuItem> {
        use crate::kit::menu::MenuItem;
        let Some(doc) = self.doc.clone() else { return vec![] };
        let song = doc.read(cx).song.clone();
        let Some(t) = song.tracks.iter().chain(&song.returns).chain(&song.main).find(|t| t.id == track).cloned() else { return vec![] };
        let us = inserts::units(&t);
        let Some(at) = us.iter().position(|u| u.key == unit) else { return vec![] };
        let u = us[at].clone();
        let rack_id = unit.strip_prefix("rack:").map(str::to_string);
        let slot = t.fx.iter().find(|s| s.key == unit).cloned();
        let me = cx.entity().downgrade();
        let (tid, k) = (track.to_string(), unit.to_string());
        let act = |f: MenuAct| { let me = me.clone(); move |_: &mut Window, cx: &mut App| { me.update(cx, |t, cx| { t.ctx_menu = None; f(t, cx); cx.notify(); }).ok(); } };
        let mut v = vec![];
        if let Some(s) = &slot {
            let running = self.live().is_some_and(|l| l.chains.lock().unwrap().slot(track, &s.key).is_some_and(|x| x.status == "ok"));
            let (tid, k) = (tid.clone(), k.clone());
            v.push(MenuItem::new("Show Plug-in Window", act(Box::new(move |t, _| {
                if let Some(l) = t.live() { let _ = l.client.send(&applink::msg::ClientMsg::Editor { track: tid.clone(), key: k.clone() }); }
            }))).disabled(!running));
        }
        {
            let (tid, k, r, off, name) = (tid.clone(), k.clone(), rack_id.clone(), u.off, u.name.clone());
            v.push(MenuItem::new(if off { "Turn On" } else { "Turn Off" }, act(Box::new(move |t, cx| {
                let what = format!("Turn {} {name}", if off { "On" } else { "Off" });
                let (tid, k, r) = (tid.clone(), k.clone(), r.clone());
                t.write(&what, cx, move |e| match &r {
                    Some(r) => e.set_rack(&tid, r, project::edit::RackFields { bypass: Some(!off), ..Default::default() }),
                    None => e.set_fx_bypass(&tid, &k, !off),
                });
            }))));
        }
        if slot.is_some() {
            let k = k.clone();
            v.push(MenuItem::new("Swap…", act(Box::new(move |t, cx| {
                if let Some(doc) = t.doc.clone() { let k = k.clone(); doc.update(cx, |_, cx| cx.emit(crate::panels::DocEvent::PickPlugin(Some(k)))); }
            }))));
        }
        v.push(MenuItem::new("Show in Track View", act(Box::new(|t, cx| {
            if let Some(doc) = t.doc.clone() { doc.update(cx, |_, cx| cx.emit(crate::panels::DocEvent::TrackView)); }
        }))));
        v.push(MenuItem::Divider);
        {
            let folded = match (&rack_id, &slot) { (Some(r), _) => t.racks.iter().any(|x| &x.id == r && x.folded), (None, Some(s)) => s.folded, _ => false };
            let (tid, k, r, name) = (tid.clone(), k.clone(), rack_id.clone(), u.name.clone());
            v.push(MenuItem::new(if folded { "Unfold" } else { "Fold" }, act(Box::new(move |t, cx| {
                let what = format!("{} {name}", if folded { "Unfold" } else { "Fold" });
                let (tid, k, r) = (tid.clone(), k.clone(), r.clone());
                t.write(&what, cx, move |e| match &r {
                    Some(r) => e.set_rack(&tid, r, project::edit::RackFields { folded: Some(!folded), ..Default::default() }),
                    None => e.set_fx_folded(&tid, &k, !folded),
                });
            }))));
        }
        let i = slot.as_ref().and_then(|s| t.fx.iter().position(|x| x.key == s.key));
        let (first, last) = match i { Some(i) => (i == 0, i + 1 == t.fx.len()), None => (at == 0, at + 1 == us.len()) };
        for (label, dir, off) in [("Move Left", -1i32, first), ("Move Right", 1, last)] {
            let (tid, k, r, name) = (tid.clone(), k.clone(), rack_id.clone(), u.name.clone());
            v.push(MenuItem::new(label, act(Box::new(move |t, cx| {
                let what = format!("Move {name} {}", if dir < 0 { "Left" } else { "Right" });
                let (tid, k, r) = (tid.clone(), k.clone(), r.clone());
                t.write(&what, cx, move |e| match (&r, i) {
                    (Some(r), _) => e.move_rack(&tid, r, dir),
                    (None, Some(i)) => e.place_unit(&tid, &k, (i as i64 + dir as i64).max(0) as usize),
                    _ => {}
                });
            }))).disabled(off));
        }
        v.push(MenuItem::Divider);
        if let Some(s) = &slot {
            let (tid2, k2) = (tid.clone(), k.clone());
            v.push(MenuItem::new("Group Plug-ins", act(Box::new(move |t, cx| {
                let (tid, k) = (tid2.clone(), k2.clone());
                t.write("Group Plug-ins", cx, move |e| { e.group_fx(&tid, &[k]); });
            }))).key("Cmd+G"));
            if let Some(r) = s.rack.clone() {
                let tid = tid.clone();
                v.push(MenuItem::new("Ungroup Plug-ins", act(Box::new(move |t, cx| { let (tid, r) = (tid.clone(), r.clone()); t.write("Ungroup Plug-ins", cx, move |e| e.ungroup_fx(&tid, &r)); }))).key("Cmd+Shift+G"));
            }
        }
        if let Some(r) = rack_id.clone() {
            let tid = tid.clone();
            v.push(MenuItem::new("Ungroup Plug-ins", act(Box::new(move |t, cx| { let (tid, r) = (tid.clone(), r.clone()); t.write("Ungroup Plug-ins", cx, move |e| e.ungroup_fx(&tid, &r)); }))).key("Cmd+Shift+G"));
        }
        v.push(MenuItem::Divider);
        let label = if rack_id.is_some() { format!("Delete {} and Its Plug-ins", u.name) } else { format!("Delete {}", u.name) };
        v.push(MenuItem::new(label.clone(), act(Box::new(move |t, cx| {
            let (tid, k) = (tid.clone(), k.clone());
            t.write(&label, cx, move |e| e.remove_units(&tid, &[k]));
        }))));
        v
    }
}
