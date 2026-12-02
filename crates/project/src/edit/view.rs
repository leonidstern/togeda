//! Reads for the GPUI panels: the comment threads (the comments doc) and the Undo History's steps.
use super::*;

impl Editor {
    /// Every comment thread, oldest first (collab.ts readThreads); none when the project has no comments doc yet.
    pub fn threads(&self) -> Vec<crate::types::Thread> {
        self.comments.as_ref().map(crate::comments::read_comments).unwrap_or_default()
    }
    /// How many changes the comments doc holds: a cheap stamp, so a read can be kept until a comment changes.
    pub fn comments_stamp(&self) -> usize { self.comments.as_ref().map_or(0, |c| c.len_ops()) }
    /// Undo History: (steps Undo can take, newest last; steps Redo can take, next first).
    pub fn undo_steps(&self) -> (Vec<undo::Step>, Vec<undo::Step>) {
        self.undo.steps()
    }
}

impl Editor {
    /// The Start Timecode (File › Set Start Timecode…; model.ts setStartTc): `[frames, fps, drop]` in meta, shared.
    pub fn set_start_tc(&mut self, frames: f64, fps: f64, drop: bool) {
        let v = llist(vec![lnum(frames.round().max(0.0)), loro::LoroValue::Double(fps), loro::LoroValue::Bool(drop)]);
        self.doc.get_map("meta").insert("startTc", v).unwrap();
        self.commit();
    }
}
