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
    pub(super) fn main_top(&self) -> f32 { rows::main_top(self.data.rows.total(), self.view.y_px, self.avail_h(), self.data.rows.main_h()) }
    /// Whether a canvas y is on Main's row.
    pub(super) fn in_main(&self, y: f32) -> bool {
        y >= self.view.top() && rows::over_main(y - self.view.top(), self.data.rows.total(), self.view.y_px, self.avail_h(), self.data.rows.main_h())
    }
    /// A press on Main's row (canvas x, y): its volume knob starts a drag, a double-click resets it to 0 dB. True when
    /// the press was on the knob; the rest of the row does nothing.
    pub(super) fn main_down(&mut self, x: f32, y: f32, dbl: bool, cx: &mut Context<Self>) -> bool {
        let Some(doc) = self.doc.clone() else { return false };
        if x < HEADER_W && self.main_inserts_down(x, y, cx) { return true; }
        if x >= HEADER_W || !Self::on_main_knob(self.main_top() + self.view.top(), x, y) { return false; }
        if dbl { mixer::write_volume(&doc, mixer::MAIN_ID, 0.0, cx); return true; }
        let song = doc.read(cx).song.clone();
        let v0 = mixer::values::db_to_pos(self.mix.read(cx).volume(&song, mixer::MAIN_ID)) as f32;
        self.knob = Some(KnobDrag { id: mixer::MAIN_ID.into(), pan: false, v0, y0: y, moved: false });
        true
    }
    fn on_main_knob(top: f32, x: f32, y: f32) -> bool {
        let (vol, _) = draw::header_knobs(0.0, top);
        x >= vol.0 && x < vol.0 + vol.2 + 40.0 && y >= vol.1 && y < vol.1 + vol.3
    }
    /// The info bar's words for the pointer on Main's row.
    pub(super) fn main_words(&self, x: f32, y: f32, cx: &App) -> String {
        if let Some(w) = self.main_insert_words(x, y, cx).filter(|_| x < HEADER_W) {
            w
        } else if x < HEADER_W && Self::on_main_knob(self.main_top() + self.view.top(), x, y) {
            "Main's volume: drag up or down · Shift: fine · double-click: 0 dB".into()
        } else if x < HEADER_W {
            "Main: every track's sound goes out here".into()
        } else {
            "Main's lane: it holds no clips".into()
        }
    }
}
