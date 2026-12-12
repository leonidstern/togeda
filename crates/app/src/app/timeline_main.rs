//! The pinned block at the foot of the arrangement, as in Live: the return tracks, then Main's row (Headers.tsx
//! MasterRow) and its own automation rows, always at the bottom whatever the track count; the tracks scroll above it and
//! the space between the last track and the block is the drop area. Their lanes hold no clips. Main's header is the name
//! and the volume knob; a return's is a track header. Neither is one of `Rows`' tracks: every hit test that takes a
//! canvas y asks `in_pin` (or `in_main`) first (the geometry is editor_core/rows.rs).
use super::*;

impl Timeline {
    /// The arrangement's height under the ruler (0 before the first paint).
    pub(crate) fn avail_h(&self) -> f32 { (self.area.get().3 - self.view.top()).max(0.0) }
    /// Main's top in the arrangement area, under the ruler.
    pub(super) fn main_top(&self) -> f32 { self.data.rows.main_top(self.avail_h()) }
    /// Whether a canvas y is on Main's block: its row or one of its own automation rows.
    pub(super) fn in_main(&self, y: f32) -> bool { y >= self.view.top() && self.data.rows.over_main(y - self.view.top(), self.avail_h()) }
    /// Whether a canvas y is on the pinned block (a return, Main or Main's own rows): no track is under it.
    pub(super) fn in_pin(&self, y: f32) -> bool { y >= self.view.top() && self.data.rows.over_pin(y - self.view.top(), self.avail_h()) }
    /// The return (its index in the project's returns) whose row is under a canvas y.
    pub(super) fn ret_at(&self, y: f32) -> Option<usize> {
        if y < self.view.top() { return None; }
        self.data.rows.ret_at(y - self.view.top(), self.avail_h()).filter(|&k| k < self.data.project.returns.len())
    }
    /// Whether a canvas y is in the drop area: the empty space between the last track and the pinned block.
    pub(super) fn in_drop_zone(&self, y: f32) -> bool {
        let dy = y - self.view.top();
        self.data.rows.drop_zone(self.view.y_px, self.avail_h()).is_some_and(|(t, h)| dy >= t && dy < t + h)
    }
    /// Return `k`'s row top in the canvas.
    pub(super) fn ret_top(&self, k: usize) -> f32 { self.view.top() + self.data.rows.ret_top(self.avail_h(), k) }
    /// A press on a return's row (canvas x, y): its header works as a track header's (S, number, volume, pan, the
    /// name; anything else selects it, so Track View shows its plug-ins); its lane holds no clips.
    pub(super) fn ret_down(&mut self, x: f32, y: f32, dbl: bool, alt: bool, cx: &mut Context<Self>) -> bool {
        let Some(k) = self.ret_at(y) else { return false };
        let Some(doc) = self.doc.clone() else { return false };
        let id = self.data.project.returns[k].id.clone();
        if x >= header_w() { return true; }
        let (top, h) = (self.ret_top(k), self.data.rows.ret_h());
        let hit = self.head_hit(&self.head_of(&id, cx), &id, x, y - top, h);
        use crate::header::Hit;
        let key = match hit { Some(Hit::Vol) => Some("vol"), Some(Hit::Pan) => Some("pan"), Some(Hit::Mute) => Some("mute"), Some(Hit::Solo) => Some("solo"), _ => None };
        if let Some(k) = key.filter(|_| self.midimap.map.on) { return self.midi_map_pick(&format!("{k}:{id}"), cx); }
        match hit {
            Some(Hit::Vol) => self.box_down(&id, false, x, y, dbl, alt, cx),
            Some(Hit::Pan) => self.box_down(&id, true, x, y, dbl, alt, cx),
            Some(Hit::Mute) => self.mute_track(&id, alt, cx),
            Some(Hit::Solo) => self.solo_track(&id, alt, false, cx),
            _ => doc.update(cx, |d, cx| d.select_track(Some(id), cx)),
        }
        true
    }
    /// The info bar's words for the pointer on a return's row.
    pub(super) fn ret_words(&self, x: f32, y: f32, cx: &App) -> Option<String> {
        let k = self.ret_at(y)?;
        let t = &self.data.project.returns[k];
        if x >= header_w() { return Some(format!("{}'s lane: a return holds no clips", t.name)); }
        let head = self.head_of(&t.id, cx);
        Some(match self.head_hit(&head, &t.id, x, y - self.ret_top(k), self.data.rows.ret_h()) {
            Some(hit) => crate::header::words(hit, &head, &t.name),
            None => format!("{}: a return track · tracks' sends play into it · click to see its plug-ins in Track View", t.name),
        })
    }
    /// Main's row for the lanes (`lanes::Env::main`): its top under the ruler and its height; None before the first paint.
    pub(crate) fn main_span(&self) -> Option<(f32, f32)> { (self.avail_h() > 0.0).then(|| (self.main_top(), self.data.rows.main_h())) }
    /// The node Main's lanes are written under (its track id in the project).
    pub(super) fn main_node(&self, cx: &App) -> Option<String> {
        self.doc.as_ref().and_then(|d| lanes::ops::main_node(&d.read(cx).song).map(str::to_string))
    }
    /// Whether a canvas y is on Main's row itself (its header and knob), not on one of its own automation rows.
    pub(super) fn on_main_row(&self, y: f32) -> bool { y < self.main_top() + self.view.top() + self.data.rows.main_h() }
    /// A press on Main's row (canvas x, y): its volume knob starts a drag, a double-click types it, an Option-click
    /// resets it to 0 dB; the rest of its header selects Main (Track View shows its plug-ins). False on its lane.
    pub(super) fn main_down(&mut self, x: f32, y: f32, dbl: bool, alt: bool, cx: &mut Context<Self>) -> bool {
        let Some(doc) = self.doc.clone() else { return false };
        if x < header_w() && self.main_inserts_down(x, y, dbl, cx) { return true; }
        if let Some(on) = self.main_check_at(x, y) {
            self.mix.update(cx, |m, cx| if on { m.toggle_bypass(cx) } else { m.toggle_mono(cx) });
            return true;
        }
        let dy = y - (self.main_top() + self.view.top());
        if x < header_w() && crate::header::on(crate::header::cue_switch(), x, dy) {
            let r = crate::header::cue_switch();
            let cue = crate::kit::toggle::switch_cue_at(r.0, r.2, x);
            self.mix.update(cx, |m, cx| m.set_cue_mode(cue, cx));
            self.status(if cue { "Cue: S cues tracks on Cue Out (Audio menu), before their faders" } else { "Solo: S solos tracks again, for you only" });
            return true;
        }
        if x >= crate::header::BODY_X && x < crate::header::body_r() && dy >= crate::header::NAME_DY.0 + crate::header::NAME_DY.1 - 1.0 && dy < crate::header::NAME_DY.0 + crate::header::NAME_DY.1 + crate::inserts::MAIN_EXTRA {
            // The loudness line: a click starts integrated loudness and the true peak again.
            if let Some(l) = self.live() { l.loud_reset(); self.status("Loudness measured again from now"); }
            return true;
        }
        if x >= header_w() { return false; }
        if !crate::header::on(crate::header::vol(), x, dy) {
            // The rest of the header selects Main, so Track View shows its plug-ins (Live's Main track).
            if let Some(id) = self.main_node(cx) { doc.update(cx, |d, cx| { d.select_track(Some(id), cx); cx.emit(crate::panels::DocEvent::TrackView); }); }
            return true;
        }
        if self.midi_map_pick("vol:master", cx) { return true; } // MIDI Map Mode picks Main's volume
        let _ = doc;
        self.box_down(mixer::MAIN_ID, false, x, y, dbl, alt, cx);
        true
    }
    /// Main's Mono (Some(false)) or Bypass (Some(true)) button under a canvas point.
    fn main_check_at(&self, x: f32, y: f32) -> Option<bool> {
        let dy = y - (self.main_top() + self.view.top());
        let inside = |r: (f32, f32, f32, f32)| x >= r.0 && x < r.0 + r.2 && dy >= r.1 && dy < r.1 + r.3;
        if inside(crate::header::mono()) { Some(false) } else if inside(crate::header::bypass()) { Some(true) } else { None }
    }
    /// The info bar's words for the pointer on Main's row.
    pub(super) fn main_words(&self, x: f32, y: f32, song: &project::Song, cx: &App) -> String {
        let (ox, oy, _, _) = self.area.get();
        let env = lanes::Env { tl: &self.data.project, song, geo: self.geo(), header_w: self.view.lanes_x(), ruler_h: self.view.top(), origin: (ox, oy), main: self.main_span(), name_dy: self.name_dys() };
        if x >= header_w() {
            if let Some(w) = self.lanes.read(cx).words(&env, x, y) { return w; }
        }
        if let Some(w) = self.main_insert_words(x, y, cx).filter(|_| x < header_w()) {
            w
        } else if let Some(bypass) = self.main_check_at(x, y).filter(|_| x < header_w()) {
            let m = self.mix.read(cx);
            (if bypass { crate::header::bypass_words(m.bypass) } else { crate::header::mono_words(m.mono) }).into()
        } else if x < header_w() && crate::header::on(crate::header::cue_switch(), x, y - (self.main_top() + self.view.top())) {
            crate::header::cue_switch_words(self.mix.read(cx).cue_mode).into()
        } else if x < header_w() && crate::header::on(crate::header::vol(), x, y - (self.main_top() + self.view.top())) {
            crate::header::words(crate::header::Hit::Vol, &crate::header::Head::default(), "Main")
        } else if x < header_w() {
            "Main: every track's sound goes out here · click to see its plug-ins in Track View".into()
        } else {
            "Main's lane: it holds no clips".into()
        }
    }
}
