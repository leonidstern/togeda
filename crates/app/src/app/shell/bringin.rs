//! A .togeda of a project this Mac already has (`editor_core::bringin`): the project opened here, and the copy's new
//! edits offered. Bring In saves a version first, then merges; Not Now leaves everything as it is. An online project
//! takes only this person's own edits (CD-55): a copy with anyone else's offers Open as New Project instead.
use super::*;
use crate::panels::alternatives::{AltEvent, Shape};
use editor_core::share::{self, SHARED_KEY};

impl Shell {
    pub(in crate::app) fn offer_bring_in(&mut self, theirs: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        let Some(doc) = self.doc.clone() else { return };
        let name = project::read_parts(&theirs).ok().and_then(|p| p.name).unwrap_or_else(|| "the other copy".into());
        match editor_core::bringin::has_new_edits(&doc.read(cx).edit, &theirs) {
            Ok(false) => return self.say(cx, format!("This project is already on this Mac, and “{name}” has nothing new. It opened the one here.")),
            Err(e) => return self.say(cx, format!("Couldn't read {}: {e}", theirs.display())),
            Ok(true) => {}
        }
        // Online (put online as a clean copy from here) is read from the app's state; offline or signed out it is local.
        let (project, live) = (doc.read(cx).edit.project_id().map(str::to_string), self.timeline.read(cx).live());
        let (Some(project), Some(live)) = (project, live) else { return self.ask_bring_in(theirs, name, false, window, cx) };
        cx.spawn_in(window, async move |this, cx| {
            let client = live.client.clone();
            let online = live.handle.spawn(async move {
                // State not read: treated as online, so only this computer's own edits come in.
                client.app_state().await.map_or(true, |s| share::shared_as(s.get(SHARED_KEY).map(String::as_str), &project).is_some())
            }).await.unwrap_or(true);
            let _ = this.update_in(cx, |this, window, cx| this.ask_bring_in(theirs, name, online, window, cx));
        }).detach();
    }

    fn ask_bring_in(&mut self, theirs: PathBuf, name: String, online: bool, window: &mut Window, cx: &mut Context<Self>) {
        let message = format!("This project is already on this Mac. “{name}” has edits it doesn't have yet. Bring In saves a version of the project first, then merges them; nothing is replaced.");
        self.show_alt(Shape::Ask { title: "Bring in the new edits?".into(), message, ok: "Bring In".into(), danger: false }, window, cx, move |this, sheet, ev, window, cx| {
            if !matches!(ev, AltEvent::Yes) { return; }
            let Some(doc) = this.doc.clone() else { return };
            let theirs = theirs.clone();
            let r = doc.update(cx, |d, cx| {
                let mine = d.edit.own_peer_set();
                let r = editor_core::bringin::bring_in_as(&mut d.edit, &theirs, online.then_some(&mine));
                if r.is_ok() { d.last_step = Some("Bring In".into()); d.changed(cx); }
                r
            });
            match r {
                Ok(line) => { this.say(cx, line); this.close_sheet(window, cx); }
                Err(e) if online && e.to_string().contains("other people") => this.ask_open_as_new(theirs, name.clone(), window, cx),
                Err(e) => sheet.update(cx, |s, cx| s.set_error(&format!("Couldn't bring them in: {e}"), cx)),
            }
        });
    }

    /// The old app's words: only their own Togeda can send those edits to this project.
    fn ask_open_as_new(&mut self, theirs: PathBuf, name: String, window: &mut Window, cx: &mut Context<Self>) {
        let message = format!("“{name}” has changes this project doesn't have, and some are by other people. Only their own Togeda can send those to this project. Open the file as a separate project on this computer instead?");
        self.show_alt(Shape::Ask { title: format!("Open “{name}”"), message, ok: "Open as New Project".into(), danger: false }, window, cx, move |this, sheet, ev, window, cx| {
            if !matches!(ev, AltEvent::Yes) { return; }
            match editor_core::bringin::open_as_new(&theirs, &crate::panels::state::Library::projects_root()) {
                Ok(file) => {
                    this.close_sheet(window, cx);
                    if !super::alternatives::open_project(&file, cx) { this.say(cx, format!("Open {} with File › Open…", file.display())); }
                }
                Err(e) => sheet.update(cx, |s, cx| s.set_error(&format!("Couldn't open it as a new project: {e}"), cx)),
            }
        });
    }
}
