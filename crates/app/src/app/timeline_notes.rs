//! Section notes for agents (Leo 2026-12-02, in place of the Plan row): a band under the ruler (below the tempo track)
//! with each section's note, the words typed after "@" in its name ("Verse @dark, sparse"; marker key `about`), in
//! full and wrapping onto more lines where a section is narrow, and "Locked from Claude" on a section agents may not
//! change (marker key `noAgent`; the lock also shades down every track). It shows while any section has a note or a
//! lock. A double-click edits a note there; the right-click menu is the section's (Edit Note for Agents…, Lock from
//! Claude). Agents read the notes through `togeda plan` and `togeda section list`.
use super::{Timeline, RULER_H};
use crate::kit::field::{FieldEvent, TextField};
use gpui::{prelude::*, Context, Window};
use project::PPQ;

/// One line of a note, and the band's padding above and below.
pub const LINE_H: f32 = 14.0;
pub const PAD: f32 = 4.0;
/// A note wraps to at most this many lines (the last one takes the rest).
pub const MOST_LINES: usize = 3;
/// The band's height for `lines` lines (none: no band).
pub fn band_h(lines: usize) -> f32 { if lines == 0 { 0.0 } else { 2.0 * PAD + LINE_H * lines as f32 } }

/// The band's state on the timeline, set at each render: how many lines its longest wrapped note takes, and the
/// picture and tempo tracks' heights above it (0 when hidden).
#[derive(Default)]
pub struct NotesState { pub lines: usize, pub tempo_h: f32, pub pic_h: f32 }

/// A section as the band draws it (ticks).
#[derive(Clone, Debug)]
pub struct NoteSec { pub s: f64, pub e: f64, pub text: String, pub locked: bool }
/// The band as the painter draws it: `y` is how far under the ruler it starts.
#[derive(Clone, Debug, Default)]
pub struct NotesOv { pub y: f32, pub lines: usize, pub secs: Vec<NoteSec> }

impl Timeline {
    fn notes_top(&self) -> f32 { RULER_H + self.notes.pic_h + self.notes.tempo_h }
    /// The band is under y.
    pub(super) fn in_notes(&self, y: f32) -> bool { self.notes.lines > 0 && (self.notes_top()..self.notes_top() + band_h(self.notes.lines)).contains(&y) }

    /// Every section with its note or lock, in ticks (the last one ends with the project, on a whole bar).
    pub(super) fn notes_ov(&self, cx: &gpui::App) -> Option<NotesOv> {
        let song = &self.doc.as_ref()?.read(cx).song;
        if !song.markers.iter().any(|m| m.about.is_some() || m.no_agent) { return None; }
        let secs = song.markers.iter().filter_map(|m| {
            let (s, e) = self.section_time(&m.id, cx)?;
            Some(NoteSec { s: s * PPQ, e: e * PPQ, text: crate::sections::note_text(m.about.as_deref(), m.no_agent), locked: m.no_agent })
        }).collect();
        Some(NotesOv { y: self.notes.pic_h + self.notes.tempo_h, lines: self.notes.lines, secs })
    }
    /// How many lines the band needs now: its longest note wrapped in its section's width (0: no band).
    pub(super) fn notes_lines(&self, window: &mut Window, cx: &gpui::App) -> usize {
        let Some(ov) = self.notes_ov(cx) else { return 0 };
        let (l, r) = (self.view.lanes_x(), self.area.get().2.max(self.view.lanes_x()));
        ov.secs.iter().filter(|s| !s.text.is_empty()).map(|s| {
            let (x0, x1) = (self.x_of_tick(s.s).max(l), self.x_of_tick(s.e).min(r));
            if x1 <= x0 { return 1; }
            super::draw::wrap_lines(window, &s.text, crate::kit::theme::T_XS, (x1 - x0 - 10.0).max(24.0), MOST_LINES).len()
        }).max().unwrap_or(1).max(1)
    }

    /// A press in the band: a double-click edits the note of the section under it.
    pub(super) fn notes_down(&mut self, x: f32, clicks: usize, window: &mut Window, cx: &mut Context<Self>) {
        if clicks < 2 || x < self.view.lanes_x() { return; }
        let tick = self.tick_at_x(x);
        let Some(id) = self.doc.as_ref().and_then(|d| d.read(cx).song.sections.iter().find(|s| tick >= s.start && s.end.is_none_or(|e| tick < e) && s.key != "all" && s.key != "start").map(|s| s.key.clone())) else { return };
        self.edit_note(&id, window, cx);
    }

    /// The section's note in a field over the band: Return keeps it (empty takes it away), Esc leaves it.
    pub(super) fn edit_note(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(m) = self.doc.as_ref().and_then(|d| d.read(cx).song.markers.iter().find(|m| m.id == id).cloned()) else { return };
        let f = cx.new(|cx| { let mut f = TextField::new("Note for agents", cx); f.inline(crate::kit::theme::T_XS, crate::kit::theme::H_CTL_XS, false); f.set_text(m.about.clone().unwrap_or_default(), cx); f.select_whole(cx); f });
        let key = id.to_string();
        self._subs.push(cx.subscribe(&f, move |this: &mut Self, _, ev: &FieldEvent, cx| {
            match ev {
                FieldEvent::Submit(s) => {
                    let (k, s) = (key.clone(), s.trim().to_string());
                    this.write(if s.is_empty() { "Remove Note for Agents" } else { "Edit Note for Agents" }, cx, |e| e.set_marker_about(&k, Some(&s)));
                    this.naming = None;
                }
                FieldEvent::Cancel => this.naming = None,
                FieldEvent::Changed(_) => return,
            }
            cx.notify();
        }));
        let x = self.x_of_tick(m.tick).max(self.view.lanes_x());
        let h = gpui::Focusable::focus_handle(f.read(cx), cx);
        window.focus(&h, cx);
        // Over the band, or right under the ruler while there is no band yet.
        self.naming = Some(super::timeline_sections::Naming { x, y: self.notes_top(), w: crate::kit::theme::W_HEADER * 1.5, field: f });
        cx.notify();
    }

    /// The info bar's words over the band.
    pub(super) fn notes_words(&self, x: f32, cx: &gpui::App) -> String {
        let tick = self.tick_at_x(x);
        let Some(song) = self.doc.as_ref().map(|d| &d.read(cx).song) else { return String::new() };
        let Some(m) = song.sections.iter().find(|s| tick >= s.start && s.end.is_none_or(|e| tick < e) && s.key != "all" && s.key != "start")
            .and_then(|s| song.markers.iter().find(|m| m.id == s.key)) else { return "Section notes for agents: type “Verse @dark, sparse” in a section's name".into() };
        let lock = if m.no_agent { " · locked from Claude: agents leave its bars as they are" } else { "" };
        match &m.about {
            Some(_) => format!("{}: its note for agents, which Claude reads before working here{lock} · double-click to edit", m.name),
            None => format!("{}: no note{lock} · double-click to write one, or type “{} @…” in its name", m.name, m.name),
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_band_grows_by_lines() { assert_eq!((super::band_h(0), super::band_h(1), super::band_h(2)), (0.0, 22.0, 36.0)); }
}
