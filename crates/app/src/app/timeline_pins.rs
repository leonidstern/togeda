//! Comment pins on the timeline (web collab.ts `openPin`, `stepThread`; ui/Collab.tsx): each comment with a place is a
//! dot in its author's color at its start on its track (on the ruler when it has no track). A click on the dot opens
//! its card in place; Go to Next / Previous Comment (Control+Option+. and ,) move to the next open comment, select
//! its bars, stop, and open its card. Resolved comments keep a dim dot but Next and Previous skip them.
use super::{PinOv, Timeline, PIN_R, RULER_H};
use crate::panels::pin_card::{PinCard, PinEvent};
use crate::pins::{self, Pick, Pin};
use crate::kit::theme;
use gpui::{AnyElement, Context, IntoElement, Subscription, anchored, deferred, point, prelude::*, px};
use project::PPQ;

/// A card's own state: the open card and what ends it.
pub struct OpenPin { card: gpui::Entity<PinCard>, _sub: Subscription }

impl Timeline {
    /// Reads the pins again (after every change of the project: comments live in their own doc, and a write there ends in `Changed`).
    pub(in crate::app) fn refresh_pins(&mut self, cx: &mut Context<Self>) {
        let Some(doc) = self.doc.clone() else { return };
        let d = doc.read(cx);
        self.pins = pins::pins(&d.song, &d.editor().threads());
        // A card whose comment is gone closes.
        if let Some(o) = &self.pin_open {
            let id = o.card.read(cx).thread().to_string();
            if !self.pins.iter().any(|p| p.thread == id) { self.pin_open = None; }
        }
    }

    /// The dots as the painter draws them: row (None: ruler), beat, a few pixels sideways when several start together.
    pub(super) fn pin_dots(&self, cx: &gpui::App) -> Vec<PinOv> {
        let rows = self.rows();
        let open = self.pin_open.as_ref().map(|o| o.card.read(cx).thread().to_string());
        let mut seen: Vec<(Option<usize>, i64)> = vec![];
        self.pins.iter().map(|p| {
            let row = p.track.as_ref().and_then(|t| rows.iter().position(|x| x == t));
            let key = (row, (p.tick / PPQ * 4.0).round() as i64);
            let k = seen.iter().filter(|s| **s == key).count();
            seen.push(key);
            PinOv { thread: p.thread.clone(), row, beat: p.tick / PPQ, dx: k as f32 * (PIN_R * 2.0 + 2.0), color: project::PALETTE[pins::person_color(&p.author)],
                resolved: p.resolved, open: open.as_deref() == Some(p.thread.as_str()) }
        }).collect()
    }
    /// A dot's center in the canvas.
    fn dot_at(&self, d: &PinOv) -> (f32, f32) {
        let x = self.view.lanes_x() + ((d.beat - self.view.x_beats) * self.view.ppb) as f32 + d.dx + PIN_R;
        let y = match d.row { Some(r) => self.row_top(r) + PIN_R + 3.0, None => RULER_H - PIN_R - 3.0 };
        (x, y)
    }
    /// The comment whose dot is under a canvas point.
    pub(super) fn pin_at(&self, x: f32, y: f32, cx: &gpui::App) -> Option<String> {
        if self.pins.is_empty() || x < self.view.lanes_x() { return None; }
        // The last drawn is on top.
        self.pin_dots(cx).into_iter().rev().find(|d| {
            let (px_, py) = self.dot_at(d);
            let on_row = d.row.is_none() || y >= self.view.top();
            on_row && (x - px_).abs() <= PIN_R + 2.0 && (y - py).abs() <= PIN_R + 2.0
        }).map(|d| d.thread)
    }

    /// A click on a dot or a pinned message in the Chat: the card opens (or closes), the view goes there, and the
    /// playhead too while stopped, never while playing (PUX-133).
    pub(in crate::app) fn open_pin(&mut self, id: &str, cx: &mut Context<Self>) {
        let was = self.pin_open.as_ref().is_some_and(|o| o.card.read(cx).thread() == id);
        if was { return self.close_pin(cx); }
        let Some(p) = self.pins.iter().find(|p| p.thread == id).cloned() else { return };
        let beat = p.tick / PPQ;
        if self.want_playing { self.show(beat) } else { self.relocate(beat); self.show(beat); }
        self.show_pin_track(&p);
        self.tempo_sel = None; // the comment's selection is the only one: Delete never takes a hidden tempo change
        self.open_card(id, cx);
        cx.notify();
    }
    fn show_pin_track(&mut self, p: &Pin) {
        let Some(t) = p.track.as_ref() else { return };
        let Some(ti) = self.data.project.tracks.iter().position(|x| &x.id == t) else { return };
        let top = self.data.rows.top(ti);
        let (_, _, _, ah) = self.area.get();
        // Only when the dot's row is out of view.
        if top < self.view.y_px || top + self.data.rows.track_h_of(ti) > self.view.y_px + (ah - self.view.top()).max(0.0) { self.show_track(t); }
    }
    fn open_card(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(doc) = self.doc.clone() else { return };
        let id = id.to_string();
        let card = cx.new(|cx| PinCard::new(doc, id, cx));
        let sub = cx.subscribe(&card, |t: &mut Self, _, ev: &PinEvent, cx| match ev { PinEvent::Close => t.close_pin(cx) });
        self.pin_open = Some(OpenPin { card, _sub: sub });
    }
    pub(super) fn close_pin(&mut self, cx: &mut Context<Self>) {
        if self.pin_open.take().is_some() { cx.notify(); }
    }

    /// Go to Next / Previous Comment: the view and playhead go there, it selects its bars (or its clip), playback
    /// stops, and its card opens. Space plays it.
    pub(in crate::app) fn step_comment(&mut self, forward: bool, cx: &mut Context<Self>) {
        let Some(doc) = self.doc.clone() else { return };
        let open = self.pin_open.as_ref().map(|o| o.card.read(cx).thread().to_string());
        let at = self.position() * PPQ;
        let i = match pins::step(&self.pins, open.as_deref(), at, forward) {
            Ok(i) => i,
            Err(m) => { *self.shared.status.lock().unwrap() = m.into(); return cx.notify(); }
        };
        let p = self.pins[i].clone();
        if self.want_playing { self.toggle_play(); }
        let beat = p.tick / PPQ;
        self.relocate(beat);
        self.show(beat);
        self.show_pin_track(&p);
        self.tempo_sel = None; // the comment's selection is the only one: Delete never takes a hidden tempo change
        match pins::pick(&doc.read(cx).song, &p) {
            Pick::Clip(id) => {
                self.sel.replace(vec![id]);
                self.share_sel(cx);
                doc.update(cx, |d, cx| d.set_range(None, cx));
            }
            Pick::Range { s, e, tracks } => {
                self.sel.clear();
                self.share_sel(cx);
                doc.update(cx, |d, cx| d.set_range(Some(crate::ranges::TimeRange { s, e, tracks }), cx));
            }
            Pick::Nothing => {
                self.sel.clear();
                self.share_sel(cx);
                doc.update(cx, |d, cx| d.set_range(None, cx));
            }
        }
        self.open_card(&p.thread, cx);
        *self.shared.status.lock().unwrap() = p.place;
        cx.notify();
    }

    /// The open card, over its dot.
    pub(super) fn pin_card_element(&self, cx: &gpui::App) -> Option<AnyElement> {
        let o = self.pin_open.as_ref()?;
        let id = o.card.read(cx).thread().to_string();
        let dot = self.pin_dots(cx).into_iter().find(|d| d.thread == id)?;
        let (x, y) = self.dot_at(&dot);
        let (ox, oy, _, _) = self.area.get();
        let at = point(px(ox + x + PIN_R + 4.0), px(oy + y + PIN_R + 2.0));
        Some(deferred(anchored().position(at).snap_to_window_with_margin(theme::sp(2.)).child(o.card.clone())).into_any_element())
    }

    /// The Chat's New Comment pop-up (and C): a comment on the selection, the clip, the playhead or the whole project
    /// opens the Chat's box on that place; Pick a Spot waits for the next click or drag on the timeline.
    pub(in crate::app) fn new_comment(&mut self, w: editor_core::chat::Where, cx: &mut Context<Self>) {
        use editor_core::chat::{anchor_for, Here, Where};
        let Some(doc) = self.doc.clone() else { return };
        if w == Where::PickSpot {
            doc.update(cx, |d, cx| { d.pick_spot = true; cx.notify(); });
            self.status("Click a moment on the timeline, or drag across bars, to comment there. Esc cancels.");
            return cx.notify();
        }
        let at = self.position() * PPQ;
        let found = {
            let d = doc.read(cx);
            let (range, clips) = (d.range.clone(), d.selected_clips.ids().to_vec());
            let here = Here { range: range.as_ref(), clips: &clips, track: d.selected_track.as_deref(), playhead: at };
            anchor_for(w, &d.song, &here)
        };
        match found {
            Some((anchor, place)) => doc.update(cx, |d, cx| d.compose(crate::panels::state::Draft { anchor, place, ask: false, plan: false }, cx)),
            None => self.status(match w { Where::Selection => "Select some time first.", _ => "Select a clip first." }),
        }
        cx.notify();
    }
    /// Esc while a spot is being picked.
    pub(in crate::app) fn cancel_pick(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(doc) = self.doc.clone() else { return false };
        if !doc.read(cx).pick_spot { return false; }
        doc.update(cx, |d, cx| { d.pick_spot = false; cx.notify(); });
        self.status("");
        true
    }
    /// The mouse went up while a spot is being picked: the selected time is a range, else the insert line (or, on the
    /// ruler, the playhead) a moment.
    pub(in crate::app) fn finish_pick(&mut self, cx: &mut Context<Self>) {
        let Some(doc) = self.doc.clone() else { return };
        if !doc.read(cx).pick_spot { return; }
        let at = self.position() * PPQ;
        let (anchor, place) = {
            let d = doc.read(cx);
            match (&d.range, &d.insert) {
                (Some(r), _) => editor_core::chat::spot(&d.song, r.s, r.e, (r.tracks.len() == 1).then(|| r.tracks[0].as_str())),
                (None, Some(i)) => editor_core::chat::spot(&d.song, i.tick, i.tick, Some(&i.track)),
                _ => editor_core::chat::spot(&d.song, at, at, None),
            }
        };
        doc.update(cx, |d, cx| { d.pick_spot = false; d.compose(crate::panels::state::Draft { anchor, place, ask: false, plan: false }, cx); });
        cx.notify();
    }

    /// Export Comments: the open comments, as a spreadsheet or as markers, into the project's Bounced Files.
    pub(in crate::app) fn export_comments(&mut self, mid: bool, cx: &mut Context<Self>) {
        let Some(doc) = self.doc.clone() else { return };
        let words = {
            let d = doc.read(cx);
            let threads = d.editor().threads();
            let n = editor_core::comment_export::count(&threads, false);
            if n == 0 { "No open comments to export.".to_string() } else {
                let folder = d.path().parent().map(std::path::Path::to_path_buf).unwrap_or_default();
                match editor_core::comment_export::write(&folder, d.name(), &d.song, &threads, mid, false) {
                    Ok((p, n)) => {
                        // With a picture the .mid starts at the project's start timecode: Pro Tools needs Spot there.
                        let tc = if mid { editor_core::comment_export::start_tc(&d.song).map(|x| x.0) } else { None };
                        format!("{} exported to Bounced Files › {}{}", if n == 1 { "1 comment".to_string() } else { format!("{n} comments") },
                            p.file_name().map_or_else(String::new, |f| f.to_string_lossy().into_owned()),
                            tc.map_or(String::new(), |t| format!(". It starts at {t}, the project's start: in Pro Tools, import it with Spot and that timecode.")))
                    }
                    Err(e) => format!("Couldn't export the comments: {e}"),
                }
            }
        };
        self.status(&words);
        cx.notify();
    }
}
