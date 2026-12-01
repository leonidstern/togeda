//! What the track headers carry besides the knobs (web ui/Headers.tsx, ui/Inserts.tsx): the "+ Audio" and "+ MIDI"
//! buttons in the corner above them, and each track's inserts, one per line right of the knobs. A click on an insert
//! selects the track (the device chain follows the selected track); the square at its left turns a plug-in on or off.
use super::draw::{hex, text, text_width};
use super::{Timeline, HEADER_W, RULER_H, TRACK_H};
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

/// A track's insert lines in the header whose top-left is (ox, y); a plug-in that is off is dimmed, its square an outline.
pub(in crate::app) fn paint_inserts(window: &mut Window, cx: &mut App, lines: &[inserts::Line], track_off: bool, ox: f32, y: f32) {
    for (i, l) in lines.iter().enumerate() {
        let r = inserts::rect(ox, y, i);
        boxed(window, r, theme::PAGE, true);
        let dim = l.off || track_off;
        if l.unit.is_some() {
            let s = (r.0 + 4.0, r.1 + (r.3 - inserts::SQUARE) / 2.0, inserts::SQUARE, inserts::SQUARE);
            if dim {
                boxed(window, s, theme::FG_3, true);
                boxed(window, (s.0 + 1.0, s.1 + 1.0, s.2 - 2.0, s.3 - 2.0), theme::PAGE, true);
            } else {
                boxed(window, s, theme::ACCENT, true);
            }
        }
        // The name fits the line: cut at a char, with an ellipsis, as the header's own text would wrap.
        let room = r.2 - inserts::NAME_X - 4.0;
        let mut name = l.name.clone();
        if text_width(window, &name, T_XS) > room {
            while name.chars().count() > 1 && text_width(window, &format!("{name}…"), T_XS) > room { name.pop(); }
            name.push('…');
        }
        let x = r.0 + if l.unit.is_some() { inserts::NAME_X } else { 6.0 };
        text(window, cx, &name, x, r.1 + (r.3 - T_XS) / 2.0 - 2.0, T_XS, hex(if dim || l.unit.is_none() { theme::FG_3 } else { theme::FG }));
    }
}

impl Timeline {
    /// Each track's insert lines for the overlay (only tracks that have plug-ins).
    pub(super) fn inserts_ov(&self, cx: &App) -> std::collections::HashMap<String, Vec<inserts::Line>> {
        let Some(doc) = &self.doc else { return Default::default() };
        let room = inserts::room(TRACK_H);
        doc.read(cx).song.tracks.iter().filter(|t| !t.fx.is_empty()).map(|t| (t.id.clone(), inserts::lines(t, room))).collect()
    }

    /// The corner's buttons: a new audio or MIDI track after the selected one (as the right-click menu's items do).
    pub(super) fn corner_down(&mut self, x: f32, y: f32, cx: &mut Context<Self>) -> bool {
        if self.doc.is_none() || y >= RULER_H || x >= HEADER_W { return false; }
        let Some(a) = inserts::add_at(x, y) else { return false };
        self.new_track(a == Add::Midi, cx);
        true
    }

    /// The info bar's words for the corner's buttons.
    pub(super) fn corner_words(&self, x: f32, y: f32) -> Option<String> {
        inserts::add_at(x, y).map(|a| inserts::add_words(a).to_string())
    }

    /// The insert line under (x, y) on track row `row`: the track, the lines, which one, and whether it is the square.
    fn insert_at(&self, x: f32, y: f32, row: usize, cx: &App) -> Option<(String, Vec<inserts::Line>, usize, bool)> {
        let doc = self.doc.as_ref()?;
        let id = self.data.project.tracks.get(row)?.id.clone();
        let song = doc.read(cx).song.clone();
        let t = song.tracks.iter().find(|t| t.id == id)?;
        let lines = inserts::lines(t, inserts::room(TRACK_H));
        let (i, square) = inserts::hit(x, y - self.row_top(row), lines.len())?;
        Some((id, lines, i, square))
    }

    /// A press on an insert: the track is selected (its devices show in the device chain); the square of a plug-in
    /// turns it on or off.
    pub(super) fn inserts_down(&mut self, x: f32, y: f32, cx: &mut Context<Self>) -> bool {
        let Some(row) = self.track_row(y) else { return false };
        let Some((id, lines, i, square)) = self.insert_at(x, y, row, cx) else { return false };
        if let Some(doc) = self.doc.clone() { let t = id.clone(); doc.update(cx, |d, cx| d.select_track(Some(t), cx)); }
        if let (true, Some(key)) = (square, lines[i].unit.clone().filter(|k| !k.starts_with("rack:"))) {
            let off = lines[i].off;
            self.write(if off { "Turn Insert On" } else { "Turn Insert Off" }, cx, |e| e.set_fx_bypass(&id, &key, !off));
        }
        true
    }

    /// The info bar's words for an insert line.
    pub(super) fn insert_words(&self, x: f32, y: f32, row: usize, cx: &App) -> Option<String> {
        let (_, lines, i, square) = self.insert_at(x, y, row, cx)?;
        let l = &lines[i];
        Some(match (&l.unit, square) {
            (None, _) => format!("{}: select the track to see them in the device chain", l.name),
            (Some(k), true) if !k.starts_with("rack:") => format!("{}: click the square to turn it {} · click the name to select the track and its devices", l.name, if l.off { "on" } else { "off" }),
            (Some(_), _) => format!("{}: click to select the track and its devices", l.name),
        })
    }
}
