//! Main's row (web main.tsx `pinOf`, Headers.tsx MasterRow): the sum of the tracks under the last one, or at the bottom
//! of the arrangement while the tracks don't fit, scrolling behind it. Its lane has no clips. Its header is the name and
//! the volume knob, held like a track header's. Main is never one of `Rows`' tracks: every hit test that takes a canvas
//! y asks `in_main` first (the geometry is editor_core/rows.rs).
use super::*;
use crate::rows;

impl Timeline {
    /// The arrangement's height under the ruler (0 before the first paint).
    pub(super) fn avail_h(&self) -> f32 { (self.area.get().3 - self.view.top()).max(0.0) }
    /// Main's top in the arrangement area, under the ruler.
    pub(super) fn main_top(&self) -> f32 { rows::main_top(self.data.rows.total(), self.view.y_px, self.avail_h(), self.data.rows.main_block_h()) }
    /// Whether a canvas y is on Main's block: its row or one of its own automation rows.
    pub(super) fn in_main(&self, y: f32) -> bool {
        y >= self.view.top() && rows::over_main(y - self.view.top(), self.data.rows.total(), self.view.y_px, self.avail_h(), self.data.rows.main_block_h())
    }
    /// Main's row for the lanes (`lanes::Env::main`): its top under the ruler and its height; None before the first paint.
    pub(super) fn main_span(&self) -> Option<(f32, f32)> { (self.avail_h() > 0.0).then(|| (self.main_top(), self.data.rows.main_h())) }
    /// The node Main's lanes are written under (its track id in the project).
    pub(super) fn main_node(&self, cx: &App) -> Option<String> {
        self.doc.as_ref().and_then(|d| lanes::ops::main_node(&d.read(cx).song).map(str::to_string))
    }
    /// Whether a canvas y is on Main's row itself (its header and knob), not on one of its own automation rows.
    pub(super) fn on_main_row(&self, y: f32) -> bool { y < self.main_top() + self.view.top() + self.data.rows.main_h() }
    /// A press on Main's row (canvas x, y): its volume knob starts a drag, a double-click resets it to 0 dB; the rest of
    /// its header selects Main (Track View shows its plug-ins). False on its lane.
    pub(super) fn main_down(&mut self, x: f32, y: f32, dbl: bool, alt: bool, cx: &mut Context<Self>) -> bool {
        let Some(doc) = self.doc.clone() else { return false };
        if x < HEADER_W && self.main_inserts_down(x, y, dbl, cx) { return true; }
        if let Some(on) = self.main_check_at(x, y) {
            self.mix.update(cx, |m, cx| if on { m.toggle_bypass(cx) } else { m.toggle_mono(cx) });
            return true;
        }
        let dy = y - (self.main_top() + self.view.top());
        if x < HEADER_W && crate::header::on(crate::header::CUE_SWITCH, x, dy) {
            let r = crate::header::CUE_SWITCH;
            let cue = crate::kit::toggle::switch_cue_at(r.0, r.2, x);
            self.mix.update(cx, |m, cx| m.set_cue_mode(cue, cx));
            self.status(if cue { "Cue: S cues tracks on Cue Out (Audio menu), before their faders" } else { "Solo: S solos tracks again, for you only" });
            return true;
        }
        if x >= crate::header::BODY_X && x < crate::header::BODY_R && dy >= crate::header::NAME_DY.0 + crate::header::NAME_DY.1 - 1.0 && dy < crate::header::NAME_DY.0 + crate::header::NAME_DY.1 + crate::inserts::MAIN_EXTRA {
            // The loudness line: a click starts integrated loudness and the true peak again.
            if let Some(l) = self.live() { l.loud_reset(); self.status("Loudness measured again from now"); }
            return true;
        }
        if x >= HEADER_W { return false; }
        if !crate::header::on(crate::header::VOL, x, dy) {
            // The rest of the header selects Main, so Track View shows its plug-ins (Live's Main track).
            if let Some(id) = self.main_node(cx) { doc.update(cx, |d, cx| d.select_track(Some(id), cx)); }
            return true;
        }
        if self.midi_map_pick("vol:master", cx) { return true; } // MIDI Map Mode picks Main's volume
        let _ = doc;
        self.box_down(mixer::MAIN_ID, false, y, dbl, alt, cx);
        true
    }
    /// Main's Mono (Some(false)) or Bypass (Some(true)) button under a canvas point.
    fn main_check_at(&self, x: f32, y: f32) -> Option<bool> {
        let dy = y - (self.main_top() + self.view.top());
        let inside = |r: (f32, f32, f32, f32)| x >= r.0 && x < r.0 + r.2 && dy >= r.1 && dy < r.1 + r.3;
        if inside(crate::header::MONO) { Some(false) } else if inside(crate::header::BYPASS) { Some(true) } else { None }
    }
    /// The info bar's words for the pointer on Main's row.
    pub(super) fn main_words(&self, x: f32, y: f32, song: &project::Song, cx: &App) -> String {
        let (ox, oy, _, _) = self.area.get();
        let env = lanes::Env { tl: &self.data.project, song, geo: self.geo(), header_w: self.view.lanes_x(), ruler_h: self.view.top(), origin: (ox, oy), main: self.main_span(), name_dy: self.name_dys() };
        if x >= HEADER_W {
            if let Some(w) = self.lanes.read(cx).words(&env, x, y) { return w; }
        }
        if let Some(w) = self.main_insert_words(x, y, cx).filter(|_| x < HEADER_W) {
            w
        } else if let Some(bypass) = self.main_check_at(x, y).filter(|_| x < HEADER_W) {
            let m = self.mix.read(cx);
            (if bypass { crate::header::bypass_words(m.bypass) } else { crate::header::mono_words(m.mono) }).into()
        } else if x < HEADER_W && crate::header::on(crate::header::CUE_SWITCH, x, y - (self.main_top() + self.view.top())) {
            crate::header::cue_switch_words(self.mix.read(cx).cue_mode).into()
        } else if x < HEADER_W && crate::header::on(crate::header::VOL, x, y - (self.main_top() + self.view.top())) {
            crate::header::words(crate::header::Hit::Vol, &crate::header::Head::default(), "Main")
        } else if x < HEADER_W {
            "Main: every track's sound goes out here · click to see its plug-ins in Track View".into()
        } else {
            "Main's lane: it holds no clips".into()
        }
    }
}
