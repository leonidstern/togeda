//! The pointer's look over the timeline (main.tsx setCursor): what a press there would do, and what a drag is doing.
//! GPUI has the Mac's own cursors only, so the old app's drawn ones become their nearest: Pro Tools' trim brackets
//! the left and right resize arrows, Live's ruler magnifier the up-down arrows (a drag down there zooms in).
use super::*;
use crate::edit::Zone;
use crate::info::Over;
use editor_core::drag_modes::Mode;
use gpui::CursorStyle as C;

impl Timeline {
    /// The cursor for the pointer at (x, y) in the canvas with the keys `m` held.
    pub(super) fn cursor_at(&self, x: f32, y: f32, m: &gpui::Modifiers, cx: &mut Context<Self>) -> C {
        if let Some(c) = self.drag_cursor() { return c; }
        if self.hand_ready(m) { return C::OpenHand; } // Space, Cmd+Option or Control+Option: a press grabs the view
        let alt = m.alt;
        if self.launch_at(x, y, cx).is_some() { return C::PointingHand; }
        if self.height_words(x, y, cx).is_some() { return C::ResizeUpDown; }
        if self.in_picture(y) { return if x >= self.view.lanes_x() { C::PointingHand } else { C::Arrow }; }
        if self.in_tempo(x, y, cx) || self.in_notes(y) { return C::Arrow; }
        if y < RULER_H {
            if x < self.view.lanes_x() { return C::Arrow; }
            if self.in_section_strip(x, y) { return if self.pill_at(x).is_some() { C::PointingHand } else { C::Arrow }; }
            if self.in_play_strip(x, y) {
                let (lx, xb, ppb) = (self.view.lanes_x(), self.view.x_beats, self.view.ppb);
                let beat = (xb + (x - lx) as f64 / ppb).max(0.0);
                return match crate::looping::grab(self.looped, x, beat, beat, |b| lx + ((b - xb) * ppb) as f32) {
                    crate::looping::Grab::End { .. } => C::ResizeLeftRight,
                    crate::looping::Grab::Move { .. } => C::OpenHand,
                    crate::looping::Grab::New { .. } => C::PointingHand,
                };
            }
            if self.ruler_mark_at(x, y, cx).is_some() { return C::ResizeLeftRight; } // a flag or the playhead's triangle
            // The bar numbers are Live's scrub area (issue #831): a click plays there. GPUI has no speaker cursor (Live's),
            // so the pointing hand, as the loop strip's click-to-play; a drag still zooms and scrolls.
            return C::PointingHand;
        }
        if self.in_pin(y) { return C::Arrow; }
        let Some(slot) = self.slot_at(y) else { return C::Arrow };
        if x < header_w() {
            let row = slot.track();
            if !matches!(slot, Slot::Track(_)) { return C::Arrow; }
            let t = &self.data.project.tracks[row];
            let head = self.head_of(&t.id, cx);
            let top = self.row_top(row);
            return match self.head_hit(&head, &t.id, x, y - top, self.data.rows.track_h_of(row)) {
                Some(crate::header::Hit::Vol | crate::header::Hit::Pan) => C::ResizeUpDown,
                _ => C::Arrow,
            };
        }
        if matches!(slot, Slot::Auto(..)) { return C::Arrow; }
        let song = match self.doc.as_ref() { Some(d) => d.read(cx).song.clone(), None => return C::Arrow };
        match self.over_at(x, y, &song, cx) {
            Over::Clip { zone, .. } => zone_cursor(zone, alt),
            Over::Lane => C::IBeam,
            _ => C::Arrow,
        }
    }

    /// While a drag runs, its own cursor wherever the pointer goes.
    fn drag_cursor(&self) -> Option<C> {
        if self.tb.nav.grab.is_some() { return Some(C::ClosedHand); }
        if self.tb.nav.head { return Some(C::ResizeLeftRight); }
        if self.tb.nav.ruler.is_some() { return Some(C::ResizeUpDown); }
        if self.height_drag.is_some() || self.knob.is_some() { return Some(C::ResizeUpDown); }
        if self.reorder.is_some() || self.launch_drag.is_some() || self.lane_drag.is_some() { return Some(C::ClosedHand); }
        if self.ins_drag.as_ref().is_some_and(|d| d.moved) || self.sec_drag.as_ref().is_some_and(|d| d.moved) { return Some(C::ClosedHand); }
        if self.range_drag.is_some() { return Some(C::IBeam); }
        if let Some(l) = &self.loop_drag {
            return Some(match l.grab { crate::looping::Grab::Move { .. } => C::ClosedHand, _ => C::ResizeLeftRight });
        }
        let d = self.drag.as_ref()?;
        Some(match d.mode {
            Mode::Slip => C::ResizeLeftRight,
            Mode::StretchL | Mode::StretchR | Mode::Roll => C::ResizeColumn,
            Mode::Move => match d.hit.zone {
                Zone::Name if d.copy => C::DragCopy,
                Zone::Name => C::ClosedHand,
                z => zone_cursor(z, false),
            },
        })
    }

    /// Works the cursor out again after the pointer moved, a press or a release; redraws only when it changed.
    pub(super) fn update_cursor(&mut self, x: f32, y: f32, m: &gpui::Modifiers, cx: &mut Context<Self>) {
        let c = self.cursor_at(x, y, m, cx);
        if c != self.cursor { self.cursor = c; cx.notify(); }
    }
}

/// A clip's part under the pointer (main.tsx hoverPart): the name bar moves (Option copies), edges trim, the fade
/// corners set fades, their diamonds bend them up or down, the loop corner repeats, and the body selects time.
fn zone_cursor(zone: Zone, alt: bool) -> C {
    match zone {
        Zone::Name => if alt { C::DragCopy } else { C::OpenHand },
        Zone::Body => C::IBeam,
        Zone::EdgeL => C::ResizeLeft,
        Zone::EdgeR | Zone::Loop => C::ResizeRight,
        Zone::FadeIn | Zone::FadeOut => C::ResizeLeftRight,
        Zone::CurveIn | Zone::CurveOut | Zone::Crossfade => C::ResizeUpDown,
    }
}
