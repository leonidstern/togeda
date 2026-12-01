//! A .togeda of a project this Mac already has (`editor_core::bringin`): the project opened here, and the copy's new
//! edits offered. Bring In saves a version first, then merges; Not Now leaves everything as it is.
use super::*;
use crate::panels::alternatives::{AltEvent, Shape};

impl Shell {
    pub(in crate::app) fn offer_bring_in(&mut self, theirs: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        let Some(doc) = self.doc.clone() else { return };
        let name = project::read_parts(&theirs).ok().and_then(|p| p.name).unwrap_or_else(|| "the other copy".into());
        match editor_core::bringin::has_new_edits(&doc.read(cx).edit, &theirs) {
            Ok(false) => return self.say(cx, format!("This project is already on this Mac, and “{name}” has nothing new. It opened the one here.")),
            Err(e) => return self.say(cx, format!("Couldn't read {}: {e}", theirs.display())),
            Ok(true) => {}
        }
        let message = format!("This project is already on this Mac. “{name}” has edits it doesn't have yet. Bring In saves a version of the project first, then merges them; nothing is replaced.");
        self.show_alt(Shape::Ask { title: "Bring in the new edits?".into(), message, ok: "Bring In".into(), danger: false }, window, cx, move |this, sheet, ev, window, cx| {
            if !matches!(ev, AltEvent::Yes) { return; }
            let Some(doc) = this.doc.clone() else { return };
            let r = doc.update(cx, |d, cx| { let r = editor_core::bringin::bring_in(&mut d.edit, &theirs); if r.is_ok() { d.last_step = Some("Bring In".into()); d.changed(cx); } r });
            match r {
                Ok(line) => { this.say(cx, line); this.close_sheet(window, cx); }
                Err(e) => sheet.update(cx, |s, cx| s.set_error(&format!("Couldn't bring them in: {e}"), cx)),
            }
        });
    }
}
