//! The Projects panel's actions and File › Show in Finder, Close Window (web Browser.tsx `trashMany`, `deleteNow`,
//! `rename`; `editor_core::projects` does the work on the folders). Opening a project is what File › Open does: the
//! save question, then Togeda opens again on it.
use super::*;
use crate::panels::alternatives::{AltEvent, Shape};
use crate::panels::browser::BrowserEvent;
use editor_core::projects as pr;

fn name_of(f: &Path) -> String {
    f.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default()
}

impl Shell {
    fn open_file(&self, cx: &App) -> Option<PathBuf> { self.doc.as_ref().map(|d| d.read(cx).edit.path.clone()) }

    fn library(&self, cx: &App) -> Option<Entity<Library>> {
        self.panels.as_ref().map(|(b, _, _)| b.read(cx).library())
    }

    fn reload_projects(&self, cx: &mut Context<Self>) {
        if let Some(l) = self.library(cx) { l.update(cx, |l, cx| { l.reload_projects(); cx.notify(); }); }
    }

    fn is_open(&self, f: &Path, cx: &App) -> bool {
        let canon = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
        // The project's own file, or anything inside its folder (an open alternative lives in <Main>/Alternatives/).
        self.open_file(cx).is_some_and(|o| { let o = canon(&o); o == canon(f) || f.parent().is_some_and(|dir| o.starts_with(canon(dir))) })
    }

    pub(super) fn projects_event(&mut self, ev: BrowserEvent, window: &mut Window, cx: &mut Context<Self>) {
        match ev {
            BrowserEvent::OpenProject(f) => {
                if self.is_open(&f, cx) { return; }
                if let Some(doc) = self.doc.clone()
                    && let Err(e) = doc.update(cx, |d, _| d.edit.flush()) { return self.say(cx, format!("Couldn't save the project first: {e}")); }
                #[cfg(feature = "native")]
                if super::super::native_menus::open_project(cx, f.clone()) { return; }
                self.say(cx, format!("Open {} with File › Open…", f.display()));
            }
            BrowserEvent::NewProject => {
                #[cfg(feature = "native")]
                window.dispatch_action(Box::new(super::super::native_menus::NewProject), cx);
                #[cfg(not(feature = "native"))]
                self.say(cx, "New projects are made in the Togeda app.");
            }
            BrowserEvent::RevealProject(f) => reveal(&f),
            BrowserEvent::RenameProject(f) => self.rename_project(f, window, cx),
            BrowserEvent::TrashProjects(list) => self.trash_projects(list, cx),
            BrowserEvent::DeleteProjects(list) => self.delete_projects(list, window, cx),
            BrowserEvent::AddFile(_) | BrowserEvent::AddPlugin(_) | BrowserEvent::OpenPlace(_) => {}
        }
    }

    /// Move to Trash (the open one too: the newest other project opens, else a new one).
    fn trash_projects(&mut self, list: Vec<PathBuf>, cx: &mut Context<Self>) {
        let Some(lib) = self.library(cx) else { return };
        let now = crate::panels::now_ms();
        let names: Vec<String> = { let l = lib.read(cx); list.iter().map(|f| l.projects.iter().find(|p| &p.file == f).map_or_else(|| name_of(f), |p| p.name.clone())).collect() };
        lib.update(cx, |l, cx| { for f in &list { l.marks.trash(f, true, now); } l.marks.save(); cx.notify(); });
        self.say(cx, if list.len() == 1 { format!("Moved “{}” to Trash.", names[0]) } else { format!("Moved {} projects to Trash.", list.len()) });
        if !list.iter().any(|f| self.is_open(f, cx)) { return; }
        // The open project went: the newest other one opens (Projects lists newest first), else a new one.
        #[cfg(feature = "native")]
        let next = { let l = lib.read(cx); l.projects.iter().find(|p| !l.marks.in_trash(&p.file)).map(|p| p.file.clone()) };
        #[cfg(feature = "native")]
        match next {
            Some(f) => { super::super::native_menus::open_project(cx, f); }
            None => super::super::native_menus::new_project(cx),
        }
    }

    /// Delete Immediately and Empty Trash…: asked once. The folders move to Music › Togeda › .Trash.
    fn delete_projects(&mut self, list: Vec<PathBuf>, window: &mut Window, cx: &mut Context<Self>) {
        if list.is_empty() { return; }
        let title = if list.len() == 1 { format!("Delete “{}” now?", name_of(&list[0])) } else { format!("Delete {} projects now?", list.len()) };
        let (it, folder) = if list.len() == 1 { ("It leaves", "Its folder moves") } else { ("They leave", "Their folders move") };
        let message = format!("{it} Projects for good. {folder} into the hidden .Trash folder in Music › Togeda, so nothing is erased and Finder can put {} back.", if list.len() == 1 { "it" } else { "them" });
        self.show_alt(Shape::Ask { title, message, ok: "Delete".into(), danger: true }, window, cx, move |this, sheet, ev, window, cx| {
            if !matches!(ev, AltEvent::Yes) { return; }
            let mut failed = None;
            for f in &list {
                if this.is_open(f, cx) { failed = Some(format!("“{}” is open: open another project first.", name_of(f))); continue; }
                match pr::delete_now(f) {
                    Ok(_) => { let mut m = pr::Marks::load(); m.forget(f); m.save(); }
                    Err(e) => failed = Some(format!("Couldn't delete “{}”: {e}", name_of(f))),
                }
            }
            this.reload_projects(cx);
            match failed {
                Some(e) => sheet.update(cx, |s, cx| s.set_error(&e, cx)),
                None => this.close_sheet(window, cx),
            }
        });
    }

    fn rename_project(&mut self, f: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.library(cx).and_then(|l| l.read(cx).projects.iter().find(|p| p.file == f).map(|p| p.name.clone())).unwrap_or_else(|| name_of(&f));
        let was = text.clone();
        self.show_alt(Shape::Name { title: "Rename Project".into(), ok: "Rename".into(), text }, window, cx, move |this, sheet, ev, window, cx| {
            let AltEvent::Name(name) = ev else { return };
            if *name == was { return this.close_sheet(window, cx); }
            // The open project is renamed from its own window, not from under it.
            if this.is_open(&f, cx) { return sheet.update(cx, |s, cx| s.set_error("This project is open: open another project to rename it.", cx)); }
            match pr::rename(&f, name) {
                Ok(now) => {
                    let mut m = pr::Marks::load();
                    m.moved(&f, &now);
                    m.save();
                    this.reload_projects(cx);
                    this.say(cx, format!("Renamed to “{name}”."));
                    this.close_sheet(window, cx);
                }
                Err(e) => sheet.update(cx, |s, cx| s.set_error(&format!("Couldn't rename it: {e}"), cx)),
            }
        });
    }

    /// File › Show in Finder: the project's folder.
    pub(super) fn show_in_finder(&self, cx: &mut Context<Self>) {
        match self.open_file(cx) {
            Some(f) => reveal(&f),
            None => self.say(cx, "This project has no folder yet."),
        }
    }

    /// File › Close Window: playback stops, then the save question, then the window closes (Togeda keeps running).
    pub(super) fn close_window(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.export_cancel.is_some() { return self.say(cx, "Wait for the export to finish, or stop it, before closing the window."); }
        self.timeline.update(cx, |t, cx| if t.rec.is_some() || t.midi_rec.is_some() || t.want_playing { t.play_stop(cx) });
        #[cfg(feature = "native")]
        super::super::native::close_window(cx);
        #[cfg(not(feature = "native"))]
        window.remove_window();
        #[cfg(feature = "native")]
        let _ = window;
    }
}

/// Shows the project's folder in the Finder (a Mac only).
fn reveal(file: &Path) {
    let dir = file.parent().unwrap_or(file);
    #[cfg(feature = "native")]
    macshell::mac::reveal(dir);
    #[cfg(not(feature = "native"))]
    let _ = dir;
}
