//! What the track headers carry besides the knobs (web ui/Headers.tsx, ui/Inserts.tsx): the "+ Audio" and "+ MIDI"
//! buttons in the corner above them, and each track's inserts, one per line right of the knobs. A click on an insert
//! selects the track (the device chain follows the selected track); the square at its left turns a plug-in on or off.
//! Each line says its latency (or why it isn't running), a drag moves it in its chain or onto another track (Option
//! copies), the right-click menu is the card's, and the "+" under them shows the browser's Plug-ins for the end of the chain.
use super::draw::{hex, text, text_width};
use super::{Timeline, header_w, RULER_H};
use crate::inserts::{self, Add};
use crate::kit::theme::{self, T_XS};
use gpui::{px, quad, transparent_black, App, BorderStyle, Context, Corners, Edges, Window};

type R = (f32, f32, f32, f32);
/// What an insert menu's item does to the timeline.
type MenuAct = Box<dyn Fn(&mut Timeline, &mut Context<Timeline>)>;
use crate::kit::bounds4 as rect;
fn boxed(window: &mut Window, r: R, color: impl theme::Tok, small: bool) {
    let c = if small { Corners::all(px(theme::R1)) } else { Corners::all(px(theme::R2)) };
    window.paint_quad(quad(rect(r), c, hex(color), Edges::default(), transparent_black(), BorderStyle::default()));
}

/// The corner's buttons ("+ Audio", "+ MIDI", Automation lit while automation shows, "+ Video"; the track count in
/// its place once the project has a picture), in the corner whose top-left is (ox, oy).
pub(in crate::app) fn paint_corner(window: &mut Window, cx: &mut App, tracks: usize, auto_show: bool, video: bool, ox: f32, oy: f32) {
    for (i, (a, label, _)) in inserts::ADD.iter().enumerate() {
        let r = inserts::add_rect(ox, oy, RULER_H, i);
        if *a == Add::Video && video {
            // A count keeps its digits: "52 tracks", else "52" where the box is too narrow (the truncation rules).
            let n = format!("{tracks} track{}", if tracks == 1 { "" } else { "s" });
            let n = crate::kit::glyph::fit_value(&n, r.2 - 4.0, |t| text_width(window, t, T_XS));
            text(window, cx, &n, r.0 + 4.0, r.1 + (r.3 - T_XS - 4.0) / 2.0, T_XS, hex(theme::FG_3));
            continue;
        }
        let lit = *a == Add::Automation && auto_show;
        boxed(window, r, if lit { theme::FILL_4_SOLID } else { theme::FILL_3_SOLID }, false);
        if *a == Add::Automation {
            // The icon (A4): a 1 px line through three points, two of them marked, as the icon set draws.
            let (gx, gy) = (r.0 + (r.2 - 16.0) / 2.0, r.1 + (r.3 - 16.0) / 2.0);
            let ink = hex(if lit { theme::WHITE } else { theme::FG_2 });
            let pts = [(2.0f32, 12.0f32), (6.0, 6.0), (10.0, 9.0), (14.0, 3.0)];
            let mut pb = gpui::PathBuilder::stroke(gpui::px(theme::LINE_W));
            for (k, (x, y)) in pts.iter().enumerate() { let p = gpui::point(gpui::px(gx + x), gpui::px(gy + y)); if k == 0 { pb.move_to(p) } else { pb.line_to(p) } }
            if let Ok(p) = pb.build() { window.paint_path(p, ink); }
            for (x, y) in &pts[1..3] { window.paint_quad(gpui::fill(gpui::Bounds::new(gpui::point(gpui::px(gx + x - 1.0), gpui::px(gy + y - 1.0)), gpui::size(gpui::px(2.0), gpui::px(2.0))), ink)); }
            continue;
        }
        let w = text_width(window, label, T_XS);
        text(window, cx, label, r.0 + (r.2 - w) / 2.0, r.1 + (r.3 - T_XS - 4.0) / 2.0, T_XS, hex(if lit { theme::WHITE } else { theme::FG }));
    }
}

/// An insert line pressed (it may be dragged): its track, unit, name, and where the press was.
pub(in crate::app) struct InsDrag { pub track: String, pub unit: String, pub name: String, pub x0: f32, pub y0: f32, pub moved: bool }

/// Where a dragged insert or plug-in would drop: the track, its key in the overlay (Main's is `MAIN_ID`), and the place
/// among its inserts.
#[derive(Clone, Debug, PartialEq)]
pub(in crate::app) struct InsOver { pub track: String, pub key: String, pub place: usize }

impl Timeline {
    /// Each track's lines after its inserts (Output, a loop, mix group, VCA, Input).
    pub(super) fn tails_ov(&self, cx: &App) -> std::collections::HashMap<String, Vec<inserts::Line>> {
        let Some(doc) = &self.doc else { return Default::default() };
        let song = &doc.read(cx).song;
        song.tracks.iter().map(|t| (t.id.clone(), inserts::tail(song, t))).filter(|(_, l)| !l.is_empty()).collect()
    }
    /// Each track's inserts for the overlay (only tracks that have plug-ins); Main's under `MAIN_ID`. Each line says
    /// what the app reports of its plug-in (latency, or why it isn't running).
    pub(super) fn inserts_ov(&self, cx: &App) -> std::collections::HashMap<String, Vec<inserts::Line>> {
        let Some(doc) = &self.doc else { return Default::default() };
        let song = &doc.read(cx).song;
        let live = self.live();
        let chains = live.as_ref().map(|l| l.chains.lock().unwrap());
        let lines = |t: &project::types::Track| {
            let mut v = inserts::lines(t);
            if let Some(c) = &chains {
                for l in v.iter_mut().filter(|l| !l.rack) {
                    l.report(c.slot(&t.id, &l.unit).map(|s| (s.status.as_str(), s.latency.unwrap_or(0.0))));
                }
            }
            v
        };
        let main = song.main.iter().map(|t| (crate::mixer::MAIN_ID.to_string(), lines(t)));
        song.tracks.iter().chain(song.returns.iter()).map(|t| (t.id.clone(), lines(t))).chain(main).filter(|(_, l)| !l.is_empty()).collect()
    }

    /// Whether the project has a picture (the corner shows the track count instead of "+ Video").
    pub(super) fn has_video(&self, cx: &App) -> bool { self.doc.as_ref().is_some_and(|d| d.read(cx).song.picture.video.is_some()) }
    /// The corner's button under (x, y).
    pub(super) fn corner_at(&self, x: f32, y: f32, cx: &App) -> Option<Add> {
        if self.doc.is_none() || y >= RULER_H || x >= header_w() { return None; }
        inserts::add_at(x, y, RULER_H, self.has_video(cx))
    }
    /// The corner's buttons: a new audio or MIDI track after the selected one (as the right-click menu's items do), or
    /// automation shown or hidden (A). "+ Video" is the caller's (it asks the Finder).
    pub(super) fn corner_down(&mut self, x: f32, y: f32, cx: &mut Context<Self>) -> bool {
        let Some(a) = self.corner_at(x, y, cx) else { return false };
        match a {
            Add::Audio | Add::Midi => self.new_track(a == Add::Midi, cx),
            Add::Automation => self.lanes.update(cx, |l, cx| { l.show = !l.show; cx.notify(); }),
            Add::Video => {}
        }
        true
    }

    /// The info bar's words for the corner's buttons.
    pub(super) fn corner_words(&self, x: f32, y: f32, cx: &App) -> Option<String> {
        let a = self.corner_at(x, y, cx)?;
        Some(if a == Add::Automation && self.lanes.read(cx).show { "Automation is drawn on the tracks (A hides it)".into() } else { inserts::add_words(a).to_string() })
    }

    /// The insert line under (x, y) in the header of `id` whose top is `top`: the track, the lines, which one, and
    /// whether it is the square.
    /// The lines as last painted on the header painted under `key` (a track's id, Main's `MAIN_ID`), whose doc id is
    /// `id`.
    fn insert_in(&self, x: f32, y: f32, key: &str, id: &str, top: f32) -> Option<(String, Vec<inserts::Line>, usize, bool)> {
        let p = self.data.painted.lock().unwrap().get(key).cloned()?;
        let (i, square) = if p.across.is_empty() { inserts::hit(x, y - top, p.y0, &p.lines, p.indent)? } else { inserts::hit_across(x, y - top, p.y0, &p.across)? };
        Some((id.to_string(), p.lines, i, square))
    }
    fn insert_at(&self, x: f32, y: f32, row: usize, _cx: &App) -> Option<(String, Vec<inserts::Line>, usize, bool)> {
        let id = self.data.project.tracks.get(row)?.id.clone();
        self.insert_in(x, y, &id, &id, self.row_top(row))
    }
    /// The insert line on Main's header.
    fn main_insert_at(&self, x: f32, y: f32, cx: &App) -> Option<(String, Vec<inserts::Line>, usize, bool)> {
        let id = self.doc.as_ref()?.read(cx).song.main.as_ref()?.id.clone();
        self.insert_in(x, y, crate::mixer::MAIN_ID, &id, self.main_top() + self.view.top())
    }
    /// Where the first line under a header's name is, as last painted (Y0 before the first paint).
    pub(super) fn lines_y0(&self, key: &str) -> f32 {
        self.data.painted.lock().unwrap().get(key).map_or(inserts::Y0, |p| p.y0)
    }

    /// A press on an insert: the track is selected (its devices show in the device chain); the square of a plug-in
    /// turns it on or off.
    pub(super) fn inserts_down(&mut self, x: f32, y: f32, dbl: bool, cx: &mut Context<Self>) -> bool {
        let Some(row) = self.track_row(y) else { return false };
        let Some(hit) = self.insert_at(x, y, row, cx) else { return false };
        if hit.1[hit.2].kind == inserts::Kind::Tail { return false; }
        self.insert_press(hit, x, y, dbl, cx);
        true
    }
    /// The same on Main's header.
    pub(super) fn main_inserts_down(&mut self, x: f32, y: f32, dbl: bool, cx: &mut Context<Self>) -> bool {
        let Some(hit) = self.main_insert_at(x, y, cx) else { return false };
        self.insert_press(hit, x, y, dbl, cx);
        true
    }
    fn insert_press(&mut self, (id, lines, i, square): (String, Vec<inserts::Line>, usize, bool), x: f32, y: f32, _dbl: bool, cx: &mut Context<Self>) {
        let l = &lines[i];
        if l.kind == inserts::Kind::Tail { return; } // where it plays and the like: the header's own click
        if let Some(doc) = self.doc.clone() { let t = id.clone(); doc.update(cx, |d, cx| d.select_track(Some(t), cx)); }
        match l.kind {
            // The "+": the browser's plug-ins, for the end of this track's chain.
            inserts::Kind::Plus => { self.pick_plugin(&id, None, cx); return; }
            // "N more": the track's devices show (the device chain follows the selected track).
            inserts::Kind::More => { self.status("Every plug-in of the track is in Track View below"); return; }
            _ => {}
        }
        let key = l.unit.clone();
        if square {
            let off = l.off;
            let what = format!("Turn {} {}", if off { "On" } else { "Off" }, l.name);
            match key.strip_prefix("rack:").map(str::to_string) {
                Some(r) => { self.write(&what, cx, |e| e.set_rack(&id, &r, project::edit::RackFields { bypass: Some(!off), ..Default::default() })); }
                None => { self.write(&what, cx, |e| e.set_fx_bypass(&id, &key, !off)); }
            }
            return;
        }
        // A click on a plug-in opens its window and the next one closes it, as Pro Tools' inserts (Leo 2026-12-03, "plugin
        // window one click open second should close"): on letting go without a move (`ins_up`); a double-click's second
        // press is that next click, so it records its own press too.
        // The name: it may be dragged to another place or track.
        self.ins_drag = Some(InsDrag { track: id, unit: key, name: l.name.clone(), x0: x, y0: y, moved: false });
    }

    /// A track's "+" (`swap` None) or an insert's Swap…: the browser shows its plug-ins for that place (Leo 2026-12-07,
    /// "like in bitwig, from browser panel not dropdown"); the header marks where the pick goes.
    pub(super) fn pick_plugin(&self, track: &str, swap: Option<String>, cx: &mut Context<Self>) {
        let at = self.line_anchor(track, swap.as_deref().unwrap_or(inserts::PLUS), cx);
        if let Some(doc) = self.doc.clone() { doc.update(cx, |_, cx| cx.emit(crate::panels::DocEvent::PickPlugin { swap, at })); }
    }
    /// Where a header's line (by its unit key) last painted, in the window: its left edge and its bottom.
    fn line_anchor(&self, track: &str, unit: &str, cx: &App) -> Option<(f32, f32)> {
        let main = self.doc.as_ref()?.read(cx).song.main.as_ref().is_some_and(|m| m.id == track);
        let (key, top) = if main { (crate::mixer::MAIN_ID.to_string(), self.main_top() + self.view.top()) } else {
            let row = self.data.project.tracks.iter().position(|t| t.id == track)?;
            (track.to_string(), self.row_top(row))
        };
        let p = self.data.painted.lock().unwrap().get(&key).cloned()?;
        let i = p.lines.iter().position(|l| l.unit == unit)?;
        let (ox, oy, _, _) = self.area.get();
        if let Some((x, _)) = p.across.get(i) { return Some((ox + x, oy + top + p.y0 + inserts::H)); }
        Some((ox + inserts::X + p.indent, oy + top + p.y0 + i as f32 * inserts::STEP + inserts::H))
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
        match l.kind {
            inserts::Kind::Plus => return Some("Add a plug-in at the end of this track's chain".into()),
            inserts::Kind::More => return Some(format!("{}: the header is too short for them all; Track View below lists every plug-in", l.name)),
            inserts::Kind::Tail => return Some(match l.unit.as_str() {
                "to" => format!("Plays into {}", l.name.trim_start_matches("→ ")),
                "loop" => "Its Output would make a feedback loop, so this track plays to the Main track.".into(),
                "mix" => format!("{}: its volume, mute, solo and selection move with the group's other tracks{}", l.name, if l.off { " (the group is off)" } else { "" }),
                "vca" => format!("Follows {}: its fader, mute and solo move this track too.", l.name.trim_start_matches("VCA: ")),
                _ => format!("Records from {}", l.name.trim_start_matches("← ")),
            }),
            _ => {}
        }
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
    /// Over a track's lanes (Live: a device dropped on a track's clips), the place is after its last insert.
    pub(super) fn ins_target(&self, x: f32, y: f32, cx: &App) -> Option<InsOver> {
        if x < 0.0 || y < self.view.top() { return None; }
        let on_lanes = x >= header_w();
        let song = self.doc.as_ref()?.read(cx).song.clone();
        let (t, key, top) = if self.in_main(y) {
            let m = song.main.as_ref()?;
            (m.clone(), crate::mixer::MAIN_ID.to_string(), self.main_top() + self.view.top())
        } else if let Some(k) = self.ret_at(y) {
            // A return's header or lane: after its inserts.
            let id = &self.data.project.returns.get(k)?.id;
            let t = song.returns.iter().find(|t| &t.id == id)?;
            (t.clone(), t.id.clone(), self.ret_top(k))
        } else {
            let row = self.track_row(y)?;
            let id = &self.data.project.tracks.get(row)?.id;
            let t = song.tracks.iter().find(|t| &t.id == id)?;
            (t.clone(), t.id.clone(), self.row_top(row))
        };
        if t.vca { return None; }
        let (lines, across): (Vec<inserts::Line>, Vec<(f32, f32)>) = self.data.painted.lock().unwrap().get(&key).map_or((vec![], vec![]), |p| (p.lines.clone(), p.across.clone()));
        let ins = inserts::inserts_in(&lines);
        let y0 = self.lines_y0(&key);
        // Lanes and the "+N" box (plug-ins a short header hides) drop after every unit, not after the shown ones.
        let total = inserts::units(&t).len();
        // A header showing no plug-ins (no room for the row) drops at the end too.
        let place = if on_lanes || (across.is_empty() && ins.is_empty()) { total } else if !across.is_empty() { inserts::place_across_all(x, &across, ins.len(), total) } else { inserts::place_at_all(y - top, y0, &lines, total) };
        Some(InsOver { track: t.id.clone(), key, place })
    }
    /// Live's drop area: under the last track (not on the returns or Main), where a dropped plug-in or card makes a new track.
    pub(super) fn below_tracks(&self, x: f32, y: f32) -> bool {
        x >= 0.0 && y >= self.view.top() && !self.in_pin(y) && self.track_row(y).is_none()
            && y - self.view.top() + self.view.y_px >= self.data.rows.top(self.data.project.tracks.len())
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
        if !d.moved {
            if !d.unit.starts_with("rack:") && let Some(live) = self.live() { live.toggle_editor(&d.track, &d.unit); }
            return;
        }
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

    /// Live: an insert or card dropped under the last track moves (Option copies) to a new track of its track's kind.
    pub(super) fn unit_to_new_track(&mut self, from: &str, unit: &str, name: &str, alt: bool, cx: &mut Context<Self>) {
        let Some(song) = self.doc.as_ref().map(|d| d.read(cx).song.clone()) else { return };
        let Some(f) = song.tracks.iter().chain(&song.returns).chain(&song.main).find(|t| t.id == from) else { return };
        let midi = f.midi;
        let n = song.tracks.iter().filter(|t| t.midi == midi && t.kind == "audio").count() + 1;
        let track_name = format!("{} {n}", if midi { "MIDI" } else { "Audio" });
        let last = song.tracks.iter().filter(|t| t.kind == "audio").last().map(|t| t.id.clone());
        let (from, unit) = (from.to_string(), unit.to_string());
        let what = if alt { format!("Copy {name} to New Track") } else { format!("Move {name} to New Track") };
        let id = self.write(&what, cx, |e| {
            let t = if midi { e.add_midi_track(&track_name, None, last.as_deref()) } else { e.add_track(&track_name, None, last.as_deref()) };
            e.copy_unit_to(&from, &unit, &t, 0, !alt);
            t
        });
        if let (Some(id), Some(doc)) = (id, self.doc.clone()) { doc.update(cx, |d, cx| d.select_track(Some(id), cx)); }
    }

    /// A card from the device chain dragged over the timeline: where it would drop.
    pub(super) fn card_over(&mut self, pos: gpui::Point<gpui::Pixels>, inside: bool, cx: &mut Context<Self>) {
        let (ox, oy, _, _) = self.area.get();
        let (x, y) = (f32::from(pos.x) - ox, f32::from(pos.y) - oy);
        let at = if inside { self.ins_target(x, y, cx) } else { None };
        if inside && at.is_none() && self.below_tracks(x, y) { self.status("Drop here for a new track"); }
        if at != self.ins_over { self.ins_over = at; cx.notify(); }
    }
    /// A card from the device chain dropped on a track header.
    pub(super) fn card_dropped(&mut self, d: &crate::panels::devices::FxDrag, pos: gpui::Point<gpui::Pixels>, alt: bool, cx: &mut Context<Self>) {
        self.ins_over = None;
        let (ox, oy, _, _) = self.area.get();
        let (x, y) = (f32::from(pos.x) - ox, f32::from(pos.y) - oy);
        let Some(to) = self.ins_target(x, y, cx) else {
            if self.below_tracks(x, y) { self.unit_to_new_track(&d.track, &d.unit, &d.name, alt, cx); }
            cx.notify();
            return;
        };
        self.drop_unit(&d.track, &d.unit, &d.name, &to, alt, cx);
        cx.notify();
    }
    /// A plug-in from the browser dropped on a track header: that track gets it there (the device chain adds it).
    pub(super) fn plugin_dropped(&mut self, d: &crate::panels::devices::PluginDrag, pos: gpui::Point<gpui::Pixels>, cx: &mut Context<Self>) {
        self.ins_over = None;
        let (ox, oy, _, _) = self.area.get();
        let (x, y) = (f32::from(pos.x) - ox, f32::from(pos.y) - oy);
        let Some(doc) = self.doc.clone() else { return };
        let Some(to) = self.ins_target(x, y, cx) else {
            if self.below_tracks(x, y) { let id = d.id.clone(); doc.update(cx, |_, cx| cx.emit(crate::panels::DocEvent::AddPluginOnNewTrack { id })); }
            cx.notify();
            return;
        };
        let Some(t) = doc.read(cx).song.tracks.iter().chain(&doc.read(cx).song.main).find(|t| t.id == to.track).cloned() else { return };
        let index = inserts::chain_index(&t, to.place);
        let (id, sound) = (d.id.clone(), d.sound.clone());
        doc.update(cx, |d, cx| { d.select_track(Some(to.track.clone()), cx); cx.emit(crate::panels::DocEvent::AddPlugin { id, index, sound }); });
        cx.notify();
    }

    /// The insert under a right press (x, y), on a track's header or Main's: its track and unit.
    pub(super) fn insert_for_menu(&self, x: f32, y: f32, cx: &App) -> Option<(String, String)> {
        if x >= header_w() { return None; }
        let (id, lines, i, _) = if self.in_main(y) { self.main_insert_at(x, y, cx)? } else { self.insert_at(x, y, self.track_row(y)?, cx)? };
        let l = &lines[i];
        (l.kind == inserts::Kind::Insert).then(|| (id, l.unit.clone()))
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
                if let Some(l) = t.live() { let _ = l.client.send(&applink::msg::ClientMsg::Editor { track: tid.clone(), key: k.clone(), close: false }); }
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
            let (tid, k) = (tid.clone(), k.clone());
            v.push(MenuItem::new("Swap…", act(Box::new(move |t, cx| {
                if let Some(doc) = t.doc.clone() { doc.update(cx, |d, cx| d.select_track(Some(tid.clone()), cx)); }
                t.pick_plugin(&tid, Some(k.clone()), cx);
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
            }))).command_key("Group Tracks"));
            if let Some(r) = s.rack.clone() {
                let tid = tid.clone();
                v.push(MenuItem::new("Ungroup Plug-ins", act(Box::new(move |t, cx| { let (tid, r) = (tid.clone(), r.clone()); t.write("Ungroup Plug-ins", cx, move |e| e.ungroup_fx(&tid, &r)); }))).command_key("Ungroup Tracks"));
            }
        }
        if let Some(r) = rack_id.clone() {
            let tid = tid.clone();
            v.push(MenuItem::new("Ungroup Plug-ins", act(Box::new(move |t, cx| { let (tid, r) = (tid.clone(), r.clone()); t.write("Ungroup Plug-ins", cx, move |e| e.ungroup_fx(&tid, &r)); }))).command_key("Ungroup Tracks"));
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
