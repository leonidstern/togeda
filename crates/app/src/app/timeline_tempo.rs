//! The tempo track (M5 of the native parity audit; web tempoEdit.ts): a row under the ruler that stays put, as Logic's
//! global Tempo and Signature tracks. Its top strip holds the time signatures, the rest the tempo line: steps jump,
//! ramps glide. Double-click adds a tempo change (on a change: removes it; in the top strip: a signature), a drag moves
//! one (Shift: fine), Option-click removes it, and the right-click menu switches Step or Ramp, types a tempo or a
//! signature, and hides the row. It shows when the project has changes, until the person chooses (prefs `tempoTrack`).
use super::{Timeline, RULER_H};
use crate::edit;
use crate::kit::field::{FieldEvent, TextField};
use crate::kit::menu::MenuItem;
use crate::tempo_track::{self as tt, H};
use gpui::{prelude::*, Context, Window};
use project::edit::TempoPut;
use project::tempo::{SigChange, TempoMap, TempoPoint};
use project::PPQ;

/// A press on a tempo change: which, where the pointer and the change were, the row's range then, and where it is now.
pub struct TempoDrag { id: String, x0: f32, y0: f32, tick0: f64, bpm0: f64, range: (f64, f64), moved: bool, tick: f64, bpm: f64 }

/// The row as the overlay draws it (ticks).
#[derive(Clone, Debug, Default)]
pub struct TempoOv {
    pub bpm0: f64,
    /// (tick, bpm, ramp, selected, under the pointer)
    pub pts: Vec<(f64, f64, bool, bool, bool)>,
    /// (tick, "7/8")
    pub sigs: Vec<(f64, String)>,
    pub range: (f64, f64),
    /// The header's line: the tempo and signature at the playhead.
    pub here: String,
    /// The tempo at the lanes' left edge (on a ramp, where the line is there).
    pub left: f64,
}

/// What a typed field in the row sets.
#[derive(Clone)]
enum Ask { Add(f64), Edit(String), Sig(f64) }

impl Timeline {
    pub(super) fn tempo_map(&self, cx: &gpui::App) -> Option<TempoMap> { self.doc.as_ref()?.read(cx).song.tempo.clone() }
    /// Whether the row shows: the person's choice, else when the project has tempo or signature changes.
    pub(super) fn tempo_shown(&self, cx: &gpui::App) -> bool {
        self.tempo_map(cx).is_some_and(|m| tt::shown(self.tempo_choice, !m.steady() || !m.sigs.is_empty()))
    }
    /// View › Show or Hide Tempo Track.
    pub(super) fn toggle_tempo(&mut self, cx: &mut Context<Self>) {
        let on = !self.tempo_shown(cx);
        self.tempo_choice = Some(on);
        crate::prefs::set("tempoTrack", serde_json::Value::Bool(on));
        if !on { self.tempo_sel = None; }
        cx.notify();
    }
    /// The row's top: under the ruler and the picture track.
    pub(super) fn tempo_top(&self) -> f32 { RULER_H + self.notes.pic_h }
    /// The row: under the ruler, from the headers' edge to the lanes' end.
    pub(super) fn in_tempo(&self, y: f32) -> bool { self.notes.tempo_h > 0.0 && (self.tempo_top()..self.tempo_top() + H).contains(&y) }

    /// The map as drawn: a drag's change where the drag has it.
    fn shown_map(&self, cx: &gpui::App) -> Option<TempoMap> {
        let m = self.tempo_map(cx)?;
        let Some(d) = self.tempo_drag.as_ref().filter(|d| d.moved) else { return Some(m) };
        let pts: Vec<TempoPoint> = m.points.iter().map(|p| if p.id == d.id { TempoPoint { tick: d.tick, bpm: d.bpm, ..p.clone() } } else { p.clone() }).collect();
        Some(TempoMap::new(m.bpm0, &pts, m.rate, m.sig0, &m.sigs))
    }
    fn tempo_range(&self, m: &TempoMap) -> (f64, f64) {
        self.tempo_drag.as_ref().map_or_else(|| tt::range(std::iter::once(m.bpm0).chain(m.points.iter().map(|p| p.bpm))), |d| d.range)
    }
    pub(super) fn x_of_tick(&self, t: f64) -> f32 { self.view.lanes_x() + ((t / PPQ - self.view.x_beats) * self.view.ppb) as f32 }
    pub(super) fn tick_at_x(&self, x: f32) -> f64 { (self.view.x_beats + (x - self.view.lanes_x()) as f64 / self.view.ppb).max(0.0) * PPQ }
    fn tempo_snap(&self, t: f64, free: bool) -> f64 { if free { t.round() } else { edit::snap(t / PPQ, self.grid_step()) * PPQ } }
    pub(super) fn tempo_point_at(&self, m: &TempoMap, x: f32, y: f32) -> Option<TempoPoint> {
        let r = self.tempo_range(m);
        tt::nearest(m.points.iter().map(|p| (self.x_of_tick(p.tick), tt::y_of(p.bpm, r, self.tempo_top()))), x, y).map(|i| m.points[i].clone())
    }
    /// The signature whose tag is under x, where the row draws it (a tag that started off to the left sits at the
    /// lanes' edge until the next one pushes it out). The project's own signature has bar 0 and no id.
    fn sig_at(&self, m: &TempoMap, x: f32) -> Option<SigChange> {
        const TAG: f32 = 32.0;
        let lx = self.view.lanes_x();
        let starts = m.sig_starts();
        let tags = starts.iter().enumerate().map(|(i, &(bar, tick, n, d))| {
            let next = starts.get(i + 1).map_or(f32::INFINITY, |s| self.x_of_tick(s.1));
            let at = self.x_of_tick(tick).max(lx.min(next - TAG));
            let id = m.sigs.iter().find(|s| s.bar == bar).map_or_else(String::new, |s| s.id.clone());
            (at, SigChange { id, bar, n, d })
        });
        tags.filter(|(at, _)| x >= at - 2.0 && x <= at + TAG).min_by(|a, b| (x - a.0).abs().total_cmp(&(x - b.0).abs())).map(|(_, s)| s)
    }
    /// The bar a signature change at `tick` goes on: the nearest whole one past the first.
    fn bar_for(m: &TempoMap, tick: f64) -> f64 { (m.bar_at(tick) + 0.5).floor().max(1.0) }
    fn bars_text(&self, t: f64, cx: &gpui::App) -> String { self.tempo_map(cx).map_or_else(String::new, |m| crate::timefmt::pos(&m, t)) }

    /// A press in the row's lanes (canvas x, y).
    pub(super) fn tempo_down(&mut self, x: f32, y: f32, alt: bool, clicks: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(m) = self.tempo_map(cx) else { return };
        if x < self.view.lanes_x() { return; }
        let p = self.tempo_point_at(&m, x, y);
        let tick = self.tick_at_x(x);
        if clicks >= 2 {
            self.tempo_drag = None;
            if let Some(p) = p { self.tempo_remove(vec![p.id], cx); return; }
            if tt::in_sig_strip(y, self.tempo_top()) {
                let bar = self.sig_at(&m, x).map_or_else(|| Self::bar_for(&m, tick), |s| s.bar);
                self.tempo_ask(Ask::Sig(bar), window, cx);
                return;
            }
            let (t, bpm) = (self.tempo_snap(tick, false).max(1.0), tt::bpm_at_y(y, self.tempo_range(&m), self.tempo_top()).round());
            let made = self.write("Add Tempo Change", cx, |e| e.edit_tempo(&[TempoPut { tick: Some(t), bpm: Some(bpm), ..Default::default() }], &[]));
            self.tempo_sel = made.and_then(|r| r.ok()).and_then(|v| v.into_iter().next());
            return;
        }
        match p {
            Some(p) if alt => self.tempo_remove(vec![p.id], cx),
            Some(p) => {
                self.tempo_sel = Some(p.id.clone());
                self.tempo_drag = Some(TempoDrag { id: p.id, x0: x, y0: y, tick0: tick, bpm0: p.bpm, range: self.tempo_range(&m), moved: false, tick: p.tick, bpm: p.bpm });
            }
            None => self.tempo_sel = None,
        }
        cx.notify();
    }
    /// A drag of a change: sideways on the grid (Shift: free), up and down by the row's scale (Shift: fine).
    pub(super) fn tempo_move(&mut self, x: f32, y: f32, shift: bool, cx: &mut Context<Self>) {
        let Some(m) = self.tempo_map(cx) else { return };
        let tick = self.tick_at_x(x);
        let Some(d) = self.tempo_drag.as_ref() else { return };
        if !d.moved && (x - d.x0).hypot(y - d.y0) < 3.0 { return; }
        let Some(i) = m.points.iter().position(|p| p.id == d.id) else { return };
        let p = &m.points[i];
        // Straight up or down changes only the tempo: a change left off the grid keeps its tick.
        let t = if (x - d.x0).abs() < 1.0 { p.tick } else { self.tempo_snap(p.tick + (tick - d.tick0), shift) };
        let (prev, next) = (if i > 0 { m.points[i - 1].tick } else { 0.0 }, m.points.get(i + 1).map_or(f64::INFINITY, |q| q.tick));
        let (t, b) = tt::dragged(t, prev, next, d.bpm0, d.y0 - y, H - tt::SIG_H - tt::BOTTOM, d.range, shift);
        let d = self.tempo_drag.as_mut().unwrap();
        (d.moved, d.tick, d.bpm) = (true, t, b);
        crate::info::canvas(cx, &format!("Tempo {} BPM at {}", tt::fmt_bpm(b), crate::timefmt::pos(&m, t)));
        cx.notify();
    }
    pub(super) fn tempo_up(&mut self, cx: &mut Context<Self>) {
        let Some(d) = self.tempo_drag.take() else { return };
        if d.moved { self.write("Move Tempo Change", cx, |e| e.edit_tempo(&[TempoPut { id: Some(d.id.clone()), tick: Some(d.tick), bpm: Some(d.bpm), ramp: None }], &[])); }
        cx.notify();
    }
    fn tempo_remove(&mut self, ids: Vec<String>, cx: &mut Context<Self>) {
        if ids.is_empty() { return; }
        self.write(if ids.len() == 1 { "Delete Tempo Change" } else { "Clear Tempo Changes" }, cx, |e| e.edit_tempo(&[], &ids));
        if self.tempo_sel.as_ref().is_some_and(|s| ids.contains(s)) { self.tempo_sel = None; }
        cx.notify();
    }
    /// Delete with a tempo change selected removes it.
    pub(super) fn tempo_delete_selected(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(id) = self.tempo_sel.clone() else { return false };
        if !self.tempo_map(cx).is_some_and(|m| m.points.iter().any(|p| p.id == id)) { return false; }
        self.tempo_remove(vec![id], cx);
        true
    }

    /// A typed tempo or signature in a field over the row.
    fn tempo_ask(&mut self, ask: Ask, window: &mut Window, cx: &mut Context<Self>) {
        let Some(m) = self.tempo_map(cx) else { return };
        let (label, value, tick) = match &ask {
            Ask::Add(t) => ("Tempo in BPM", tt::fmt_bpm(m.bpm_at(*t)), *t),
            Ask::Edit(id) => { let Some(p) = m.points.iter().find(|p| &p.id == id) else { return }; ("Tempo in BPM", tt::fmt_bpm(p.bpm), p.tick) }
            Ask::Sig(bar) => { let (n, d) = m.sigs.iter().find(|s| s.bar == *bar).map_or_else(|| m.sig_at(m.tick_of_bar(*bar)), |s| (s.n, s.d)); ("Signature, as 7/8", format!("{n}/{d}"), m.tick_of_bar(*bar)) }
        };
        let f = cx.new(|cx| { let mut f = TextField::new(label, cx); f.inline(crate::kit::theme::T_XS, crate::kit::theme::H_CTL_XS, false); f.set_text(value, cx); f.select_whole(cx); f });
        self._subs.push(cx.subscribe(&f, move |this: &mut Self, _, ev: &FieldEvent, cx| {
            match ev {
                FieldEvent::Submit(s) => { this.naming = None; this.tempo_typed(&ask, s, cx); }
                FieldEvent::Cancel => this.naming = None,
                FieldEvent::Changed(_) => return,
            }
            cx.notify();
        }));
        let x = self.x_of_tick(tick).max(self.view.lanes_x());
        let h = gpui::Focusable::focus_handle(f.read(cx), cx);
        window.focus(&h, cx);
        self.naming = Some(super::timeline_sections::Naming { x, y: self.tempo_top(), w: crate::kit::theme::W_HEADER * 0.6, field: f });
        cx.notify();
    }
    fn tempo_typed(&mut self, ask: &Ask, s: &str, cx: &mut Context<Self>) {
        match ask {
            Ask::Add(_) | Ask::Edit(_) if s.trim().is_empty() => {}
            Ask::Add(t) => match tt::parse_bpm(s) {
                Ok(b) => {
                    let t = *t;
                    let made = self.write("Add Tempo Change", cx, |e| e.edit_tempo(&[TempoPut { tick: Some(t), bpm: Some(b), ..Default::default() }], &[]));
                    self.tempo_sel = made.and_then(|r| r.ok()).and_then(|v| v.into_iter().next());
                }
                Err(e) => self.status(e),
            },
            Ask::Edit(id) => match tt::parse_bpm(s) {
                Ok(b) => { let id = id.clone(); self.write("Change Tempo", cx, |e| e.edit_tempo(&[TempoPut { id: Some(id), bpm: Some(b), ..Default::default() }], &[])); }
                Err(e) => self.status(e),
            },
            Ask::Sig(bar) => match tt::parse_sig(s) {
                Ok((n, d)) => {
                    let (bar, m) = (*bar, self.tempo_map(cx));
                    let id = m.and_then(|m| m.sigs.iter().find(|x| x.bar == bar).map(|x| x.id.clone()));
                    if bar == 0.0 { self.write("Time Signature", cx, |e| e.set_sig(n, d)); }
                    else { self.write("Time Signature Change", cx, |e| e.edit_sigs(&[(id, bar, n as f64, d)], &[])); }
                }
                Err(e) => if !s.trim().is_empty() { self.status(e) },
            },
        }
    }

    /// Add Tempo Change at <bar>…: the row's menu and the ruler's.
    pub(super) fn tempo_add_item(&self, tick: f64, cx: &mut Context<Self>) -> MenuItem {
        let t = self.tempo_snap(tick, false).max(1.0);
        let me = cx.entity().downgrade();
        MenuItem::new(format!("Add Tempo Change at {}…", self.bars_text(t, cx)), move |w: &mut Window, cx: &mut gpui::App| {
            me.update(cx, |this, cx| { this.ctx_menu = None; this.tempo_ask(Ask::Add(t), w, cx); }).ok();
        })
    }
    /// The row's right-click menu: the change or signature under the pointer, adding, hiding, clearing.
    pub(super) fn tempo_items(&self, tick: f64, x: f32, y: f32, cx: &mut Context<Self>) -> Vec<MenuItem> {
        let Some(m) = self.tempo_map(cx) else { return vec![] };
        let me = cx.entity().downgrade();
        let run = |f: Box<dyn Fn(&mut Timeline, &mut Window, &mut Context<Timeline>)>| {
            let me = me.clone();
            move |w: &mut Window, cx: &mut gpui::App| { me.update(cx, |t, cx| { t.ctx_menu = None; f(t, w, cx); cx.notify(); }).ok(); }
        };
        let mut items = vec![];
        let p = (x >= self.view.lanes_x()).then(|| self.tempo_point_at(&m, x, y)).flatten();
        let s = (x >= self.view.lanes_x() && tt::in_sig_strip(y, self.tempo_top())).then(|| self.sig_at(&m, x)).flatten();
        if let Some(p) = p {
            let set = |ramp: bool| { let id = p.id.clone(); run(Box::new(move |t, _, cx| { t.write(if ramp { "Ramp Tempo" } else { "Step Tempo" }, cx, |e| e.edit_tempo(&[TempoPut { id: Some(id.clone()), ramp: Some(ramp), ..Default::default() }], &[])); })) };
            let (edit_id, del_id) = (p.id.clone(), p.id.clone());
            items.extend([
                MenuItem::new("Step", set(false)).checked(!p.ramp),
                MenuItem::new("Ramp from the Change Before", set(true)).checked(p.ramp),
                MenuItem::Divider,
                MenuItem::new("Edit Tempo…", run(Box::new(move |t, w, cx| t.tempo_ask(Ask::Edit(edit_id.clone()), w, cx)))),
                MenuItem::new("Delete Tempo Change", run(Box::new(move |t, _, cx| t.tempo_remove(vec![del_id.clone()], cx)))),
                MenuItem::Divider,
            ]);
        } else if let Some(s) = s {
            let (bar, id) = (s.bar, s.id.clone());
            items.push(MenuItem::new("Edit Time Signature…", run(Box::new(move |t, w, cx| t.tempo_ask(Ask::Sig(bar), w, cx)))));
            if !id.is_empty() {
                items.push(MenuItem::new("Delete Time Signature Change", run(Box::new(move |t, _, cx| { let id = id.clone(); t.write("Delete Time Signature Change", cx, |e| e.edit_sigs(&[], &[id])); }))));
            }
            items.push(MenuItem::Divider);
        }
        let bar = Self::bar_for(&m, tick);
        let all: Vec<String> = m.points.iter().map(|p| p.id.clone()).collect();
        items.extend([
            self.tempo_add_item(tick, cx),
            MenuItem::new(format!("Add Time Signature Change at Bar {}…", bar + 1.0), run(Box::new(move |t, w, cx| t.tempo_ask(Ask::Sig(bar), w, cx)))),
            MenuItem::Divider,
            MenuItem::new("Hide Tempo Track", run(Box::new(|t, _, cx| t.toggle_tempo(cx)))),
            MenuItem::Divider,
            MenuItem::new("Clear Tempo Changes", run(Box::new(move |t, _, cx| t.tempo_remove(all.clone(), cx)))).disabled(m.steady()),
        ]);
        items
    }

    /// The row for the overlay (None while hidden).
    pub(super) fn tempo_ov(&self, cx: &gpui::App) -> Option<TempoOv> {
        if self.notes.tempo_h <= 0.0 { return None; }
        let m = self.shown_map(cx)?;
        let range = self.tempo_range(&m);
        let at = self.view.playhead * PPQ;
        let (n, d) = m.sig_at(at);
        Some(TempoOv {
            bpm0: m.bpm0,
            pts: m.points.iter().map(|p| (p.tick, p.bpm, p.ramp, self.tempo_sel.as_ref() == Some(&p.id), self.tempo_hover.as_ref() == Some(&p.id))).collect(),
            sigs: m.sig_starts().into_iter().map(|(_, t, n, d)| (t, format!("{n}/{d}"))).collect(),
            range,
            here: format!("{} BPM · {n}/{d}", tt::fmt_bpm(m.bpm_at(at))),
            left: m.bpm_at(self.view.x_beats.max(0.0) * PPQ),
        })
    }
    /// The change under the pointer grows a little.
    pub(super) fn tempo_hover_at(&mut self, x: f32, y: f32, cx: &mut Context<Self>) {
        let h = if self.in_tempo(y) && x >= self.view.lanes_x() { self.tempo_map(cx).and_then(|m| self.tempo_point_at(&m, x, y)).map(|p| p.id) } else { None };
        if h != self.tempo_hover { self.tempo_hover = h; cx.notify(); }
    }
    /// The info bar's words over the row.
    pub(super) fn tempo_words(&self, x: f32, y: f32, cx: &gpui::App) -> String {
        let Some(m) = self.tempo_map(cx) else { return String::new() };
        if x < self.view.lanes_x() { return "Tempo track: double-click its line to add a tempo change, the top strip a time signature · right-click for more".into(); }
        let p = self.tempo_point_at(&m, x, y);
        let tick = self.tick_at_x(x);
        if tt::in_sig_strip(y, self.tempo_top()) {
            let (n, d) = m.sig_at(tick);
            return match self.sig_at(&m, x) {
                Some(s) if s.id.is_empty() => format!("Time signature {}/{}, the project's own: double-click to change it", s.n, s.d),
                Some(s) => format!("Time signature {}/{} from bar {}: double-click to change it · right-click to delete it", s.n, s.d, s.bar + 1.0),
                None => format!("Time signature {n}/{d}: double-click to add a change at bar {}", Self::bar_for(&m, tick) + 1.0),
            };
        }
        match p {
            Some(p) => format!("Tempo {} BPM at {}, {}: drag to move it (Shift: fine) · double-click or Option-click: remove it · right-click: Step or Ramp",
                tt::fmt_bpm(p.bpm), crate::timefmt::pos(&m, p.tick), if p.ramp { "a ramp from the change before" } else { "a step" }),
            None => format!("Tempo {} BPM: double-click to add a tempo change here · right-click for more", tt::fmt_bpm(m.bpm_at(tick))),
        }
    }
}
