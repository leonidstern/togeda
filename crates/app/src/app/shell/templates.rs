//! File › Save as Template… (editor_core::templates): the open project's setup, under a name, in Music › Togeda ›
//! Templates. New from Template ▸ and the default template are the File menu's own (native_menus.rs).
use super::*;
use crate::panels::ask::{AskEvent, Shape};
use editor_core::templates;

impl Shell {
    pub(super) fn save_as_template(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(file) = self.doc.as_ref().map(|d| d.read(cx).edit.path.clone()) else { return };
        let text = file.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
        let ticks = ["Include Audio", "Include Sections"];
        self.show_ask_ticks(Shape::Name { title: "Save as Template".into(), ok: "Save".into(), text }, &ticks, window, cx, |this, sheet, ev, window, cx| {
            let AskEvent::Name(name) = ev else { return };
            let Some(doc) = this.doc.clone() else { return };
            if let Err(e) = doc.update(cx, |d, _| d.edit.flush()) { return sheet.update(cx, |s, cx| s.set_error(&format!("Couldn't save the project first: {e}"), cx)); }
            let (audio, sections) = { let s = sheet.read(cx); (s.ticked(0), s.ticked(1)) };
            let path = doc.read(cx).edit.path.clone();
            let root = crate::panels::state::Library::projects_root();
            match templates::save_as(&path, &editor_core::trackcopy::audio_dirs(&path), name, &root, audio, sections) {
                Ok(_) => {
                    this.say(cx, format!("Saved the template “{name}”. File › New from Template starts a project from it."));
                    this.close_sheet(window, cx);
                    #[cfg(feature = "native")]
                    super::super::native_menus::refresh(cx);
                }
                Err(e) => sheet.update(cx, |s, cx| s.set_error(&format!("Couldn't save the template: {e}"), cx)),
            }
        });
    }
}
