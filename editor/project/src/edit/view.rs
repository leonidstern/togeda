//! Reads for the GPUI panels: the comment threads (the comments doc) and the Undo History's steps.
use super::*;

impl Editor {
    /// Every comment thread, oldest first (collab.ts readThreads); none when the project has no comments doc yet.
    pub fn threads(&self) -> Vec<crate::types::Thread> {
        self.comments.as_ref().map(crate::comments::read_comments).unwrap_or_default()
    }
    /// Undo History: (steps Undo can take, newest last; steps Redo can take, next first).
    pub fn undo_steps(&self) -> (Vec<undo::Step>, Vec<undo::Step>) {
        self.undo.steps()
    }
}

impl Editor {
    /// Project Settings' Start Timecode (model.ts setStartTc): `[frames, fps, drop]` in meta, shared.
    pub fn set_start_tc(&mut self, frames: f64, fps: f64, drop: bool) {
        let v = llist(vec![lnum(frames.round().max(0.0)), loro::LoroValue::Double(fps), loro::LoroValue::Bool(drop)]);
        self.doc.get_map("meta").insert("startTc", v).unwrap();
        self.commit();
    }
}
