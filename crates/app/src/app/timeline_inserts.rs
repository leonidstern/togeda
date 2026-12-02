//! What the track headers carry besides the knobs (web ui/Headers.tsx, ui/Inserts.tsx): the "+ Audio" and "+ MIDI"
//! buttons in the corner above them, and each track's inserts, one per line right of the knobs. A click on an insert
//! selects the track (the device chain follows the selected track); the square at its left turns a plug-in on or off.
use super::draw::{hex, text, text_width};
use super::{Timeline, HEADER_W, RULER_H};
use crate::inserts::{self, Add};
use crate::kit::theme::{self, T_XS};
use gpui::{px, quad, transparent_black, App, BorderStyle, Context, Corners, Edges, Window};

type R = (f32, f32, f32, f32);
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
/// off is dimmed, its square an outline.
pub(in crate::app) fn paint_inserts(window: &mut Window, cx: &mut App, lines: &[inserts::Line], track_off: bool, ox: f32, y: f32) {
    for (i, l) in lines.iter().enumerate() {
        let r = inserts::rect(ox, y, i);
        boxed(window, r, theme::PAGE, true);
        let dim = l.off || track_off;
        let s = (r.0 + 4.0, r.1 + (r.3 - inserts::SQUARE) / 2.0, inserts::SQUARE, inserts::SQUARE);
        if dim {
            boxed(window, s, theme::FG_3, true);
            boxed(window, (s.0 + 1.0, s.1 + 1.0, s.2 - 2.0, s.3 - 2.0), theme::PAGE, true);
        } else {
            boxed(window, s, theme::ACCENT, true);
        }
        // The full name; only one wider than the line (about 35 letters) is cut, at a char, with an ellipsis.
        let room = r.2 - inserts::NAME_X - 4.0;
        let mut name = l.name.clone();
        if text_width(window, &name, T_XS) > room {
            while name.chars().count() > 1 && text_width(window, &format!("{name}…"), T_XS) > room { name.pop(); }
            name.push('…');
        }
        text(window, cx, &name, r.0 + inserts::NAME_X, r.1 + (r.3 - T_XS) / 2.0 - 2.0, T_XS, hex(if dim { theme::FG_3 } else { theme::FG }));
    }
}

impl Timeline {
    /// Each track's insert lines for the overlay (only tracks that have plug-ins); Main's under `MAIN_ID`.
    pub(super) fn inserts_ov(&self, cx: &App) -> std::collections::HashMap<String, Vec<inserts::Line>> {
        let Some(doc) = &self.doc else { return Default::default() };
        let song = &doc.read(cx).song;
        let main = song.main.iter().map(|t| (crate::mixer::MAIN_ID.to_string(), inserts::lines(t)));
        song.tracks.iter().map(|t| (t.id.clone(), inserts::lines(t))).chain(main).filter(|(_, l)| !l.is_empty()).collect()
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
        self.insert_press(hit, cx);
        true
    }
    /// The same on Main's header.
    pub(super) fn main_inserts_down(&mut self, x: f32, y: f32, cx: &mut Context<Self>) -> bool {
        let Some(hit) = self.main_insert_at(x, y, cx) else { return false };
        self.insert_press(hit, cx);
        true
    }
    fn insert_press(&mut self, (id, lines, i, square): (String, Vec<inserts::Line>, usize, bool), cx: &mut Context<Self>) {
        if let Some(doc) = self.doc.clone() { let t = id.clone(); doc.update(cx, |d, cx| d.select_track(Some(t), cx)); }
        let key = lines[i].unit.clone();
        if square && !lines[i].rack {
            let off = lines[i].off;
            self.write(if off { "Turn Insert On" } else { "Turn Insert Off" }, cx, |e| e.set_fx_bypass(&id, &key, !off));
        }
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
        Some(if square && !l.rack {
            format!("{}: click the square to turn it {} · click the name to select the track and its devices", l.name, if l.off { "on" } else { "off" })
        } else {
            format!("{}: click to select the track and its devices", l.name)
        })
    }
}
