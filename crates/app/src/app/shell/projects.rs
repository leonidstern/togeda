//! The Projects panel's actions and File › Show in Finder, Close Window (web Browser.tsx `trashMany`, `deleteNow`,
//! `rename`; `editor_core::projects` does the work on the folders). Opening a project is what File › Open does: the
//! tab (or the tab it is already in).
use super::*;
use crate::panels::ask::{AskEvent, Shape};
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
        // The project's own file, or anything inside its folder.
        self.open_file(cx).is_some_and(|o| { let o = canon(&o); o == canon(f) || f.parent().is_some_and(|dir| o.starts_with(canon(dir))) })
    }

    pub(super) fn projects_event(&mut self, ev: BrowserEvent, window: &mut Window, cx: &mut Context<Self>) {
        match ev {
            BrowserEvent::OpenProject(f) => {
                // A new tab, or the tab it is already open in (the Tabs view owns the window's projects).
                if self.is_open(&f, cx) { return; }
                cx.defer(move |cx| { super::super::tabs::open_path(cx, f); });
            }
            BrowserEvent::NewProject => {
                let _ = window;
                cx.defer(super::super::tabs::new_project);
            }
            BrowserEvent::RevealProject(f) => reveal(&f),
            BrowserEvent::RenameProject(f) => self.rename_project(f, window, cx),
            BrowserEvent::TrashProjects(list) => self.trash_projects(list, cx),
            BrowserEvent::DeleteProjects(list) => self.delete_projects(list, window, cx),
            BrowserEvent::CopyAgentLink(f) => self.copy_link_of(&f, cx),
            BrowserEvent::LockProject(f, want) => self.lock_project(&f, want, cx),
            BrowserEvent::ImportTracksFrom(f) => self.show_pick(f, window, cx),
            BrowserEvent::Combine(list) => self.combine_projects(list, window, cx),
            BrowserEvent::AddPlugin(_) | BrowserEvent::AddPluginSound { .. } | BrowserEvent::AddPreset(_) | BrowserEvent::AddFetched { .. } | BrowserEvent::Say(_) | BrowserEvent::MoveSection { .. } | BrowserEvent::CancelPick => {}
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
        let next = { let l = lib.read(cx); l.projects.iter().find(|p| !l.marks.in_trash(&p.file)).map(|p| p.file.clone()) };
        // The next one opens in a tab, then the trashed project's tab closes.
        cx.defer(move |cx| {
            let t = super::super::tabs::open_path;
            match next { Some(f) => { t(cx, f); } None => super::super::tabs::new_project(cx) }
            for f in list { super::super::tabs::close_path(cx, f); }
        });
    }

    /// Copy Link for Agent on a project of the list (its .togeda on this Mac).
    fn copy_link_of(&mut self, f: &Path, cx: &mut Context<Self>) {
        let Some(id) = project::read_parts(f).ok().and_then(|p| p.project) else { return self.say(cx, "This project has no link for agents yet.") };
        if let Some(folder) = f.parent() { editor_core::agentlink::write_agents_md(folder); }
        cx.write_to_clipboard(gpui::ClipboardItem::new_string(editor_core::agentlink::text(&id, &name_of(f), true)));
        self.say(cx, "Copied the link for agents.");
    }

    /// Lock to This Mac / Unlock from This Mac on a project of the list: the app keeps the flag.
    fn lock_project(&mut self, f: &Path, want: bool, cx: &mut Context<Self>) {
        let id = project::read_parts(f).ok().and_then(|p| p.project);
        self.lock_id(id.as_deref(), want, cx);
    }

    /// Combine into One Project…: asked once, then the others become Inactive groups of the Main.
    fn combine_projects(&mut self, list: Vec<PathBuf>, window: &mut Window, cx: &mut Context<Self>) {
        let plan = match pr::combine_plan(&list) { Ok(p) => p, Err(e) => return self.say(cx, e.to_string()) };
        let names: Vec<String> = plan.others.iter().map(|(_, n)| format!("“{n}”")).collect();
        let message = format!("{} become{} Inactive group{} of “{}”, with their tracks, plug-ins and audio. Their old folders go to the Trash; the projects as they were stay in its Backups.",
            names.join(", "), if names.len() == 1 { "s an" } else { "" }, if names.len() == 1 { "" } else { "s" }, plan.name);
        self.show_ask(Shape::Ask { title: "Combine into One Project".into(), message, ok: "Combine".into(), danger: false }, window, cx, move |this, sheet, ev, window, cx| {
            if !matches!(ev, AskEvent::Yes) { return; }
            // The window writes the open project's folder: it can't be one of the projects being moved.
            let open = |d: &Path| this.is_open(&d.join("x"), cx);
            let me = editor_core::account::id();
            match pr::combine(&plan, &me, &open) {
                Ok(line) => { this.reload_projects(cx); this.say(cx, line); this.close_sheet(window, cx); }
                Err(e) => sheet.update(cx, |s, cx| s.set_error(&format!("Couldn't combine: {e}"), cx)),
            }
        });
    }

    /// Delete Immediately and Empty Trash…: asked once. The folders move to Music › Togeda › .Trash.
    fn delete_projects(&mut self, list: Vec<PathBuf>, window: &mut Window, cx: &mut Context<Self>) {
        if list.is_empty() { return; }
        let title = if list.len() == 1 { format!("Delete “{}” now?", name_of(&list[0])) } else { format!("Delete {} projects now?", list.len()) };
        let (it, folder) = if list.len() == 1 { ("It leaves", "Its folder moves") } else { ("They leave", "Their folders move") };
        let message = format!("{it} Projects for good. {folder} into the hidden .Trash folder in Music › Togeda, so nothing is erased and Finder can put {} back.", if list.len() == 1 { "it" } else { "them" });
        self.show_ask(Shape::Ask { title, message, ok: "Delete".into(), danger: true }, window, cx, move |this, sheet, ev, window, cx| {
            if !matches!(ev, AskEvent::Yes) { return; }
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
        self.show_ask(Shape::Name { title: "Rename Project".into(), ok: "Rename".into(), text }, window, cx, move |this, sheet, ev, window, cx| {
            let AskEvent::Name(name) = ev else { return };
            if *name == was { return this.close_sheet(window, cx); }
            // A project open in any tab is renamed from there, not from under it.
            let canon = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
            let in_tab = super::super::tabs::open_files(cx).iter().any(|o| { let o = canon(o); o == canon(&f) || f.parent().is_some_and(|dir| o.starts_with(canon(dir))) });
            if this.is_open(&f, cx) || in_tab { return sheet.update(cx, |s, cx| s.set_error("This project is open in a tab: close its tab to rename it.", cx)); }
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
    /// File › Save a Copy… (deeper recs 9): the whole project into a new folder in Music › Togeda, then opened there.
    /// A read-only project's edits go with it, so the read-only one is left with nothing unsaved.
    pub(super) fn save_a_copy(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let Some(doc) = self.doc.clone() else { return };
        let root = Library::projects_root();
        let made = std::fs::create_dir_all(&root).map_err(anyhow::Error::from).and_then(|_| doc.update(cx, |d, _| d.edit.save_copy(&root)));
        match made {
            Ok(file) => {
                doc.update(cx, |d, _| if d.edit.read_only().is_some() { d.edit.dirty = false; });
                self.reload_projects(cx);
                let folder = file.parent().map(|p| p.display().to_string()).unwrap_or_default();
                if !super::ask::open_project(&file, cx) { self.say(cx, format!("Saved a copy in {folder}. Open it with File › Open….")); }
                else { self.say(cx, format!("Saved a copy in {folder}.")); }
            }
            Err(e) => self.say(cx, format!("Couldn't save a copy: {e}")),
        }
    }

    /// File › Save As… (#835): the Mac's save panel proposes Music › Togeda › <name>; the project, unsaved edits
    /// included, goes there under the picked name with its whole folder (editor_core::save_as), and this tab now has
    /// the new one open at the same spot. The old project stays as last saved. `TOGEDA_TEST_SAVE_AS` stands in for
    /// the panel (a path) in tests and shots, where no panel can show.
    pub(super) fn save_as(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(doc) = self.doc.clone() else { return };
        if self.exporting() { return self.say(cx, "Wait for the export to finish, then Save As."); }
        if let Ok(p) = std::env::var("TOGEDA_TEST_SAVE_AS") { return self.save_as_to(p.into(), window, cx); }
        let root = Library::projects_root();
        let _ = std::fs::create_dir_all(&root);
        let name = editor_core::trackcopy::folder_name(&doc.read(cx).edit.name);
        let rx = cx.prompt_for_new_path(&root, Some(&name));
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(picked))) = rx.await else { return };
            let _ = this.update_in(cx, |this, window, cx| this.save_as_to(picked, window, cx));
        }).detach();
    }

    /// Save As into `picked` (the save panel already asked Replace for a taken name).
    pub(super) fn save_as_to(&mut self, picked: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        let Some(doc) = self.doc.clone() else { return };
        let folder = editor_core::save_as::folder_of(&picked);
        let old = doc.read(cx).edit.path.clone();
        // A project open in another tab is never replaced from under it.
        let canon = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
        let in_tab = folder.exists() && canon(&folder) != old.parent().map(canon).unwrap_or_default()
            && super::super::tabs::open_files(cx).iter().any(|o| o.parent().map(canon) == Some(canon(&folder)));
        if in_tab { return self.say(cx, format!("Couldn't save as: “{}” is open in a tab. Close its tab first.", folder.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default())); }
        let free = editor_core::record::free_bytes(&folder);
        let made = doc.update(cx, |d, _| {
            let plan = editor_core::save_as::begin(&mut d.edit, &picked, true, free)?;
            plan.copy_rest()?;
            anyhow::Ok(plan.file)
        });
        let file = match made { Ok(f) => f, Err(e) => return self.say(cx, format!("Couldn't save as: {e}")) };
        #[cfg(feature = "native")]
        { macshell::mac::note_recent(&file); super::super::native_menus::refresh(cx); }
        self.reload_projects(cx);
        let spot = self.timeline.read(cx).spot(file.clone());
        spot.hand_over();
        let line = format!("Saved as “{}” in {}.", name_of(&file), file.parent().and_then(|p| p.parent()).map(|p| p.display().to_string()).unwrap_or_default());
        if super::super::tabs::has_tabs(cx) {
            cx.defer(move |cx| { super::super::tabs::replace(cx, old, file, line); });
        } else {
            // No tabs (tests, shots): this window keeps the old project, its edits now saved in the new one.
            doc.update(cx, |d, _| d.edit.discard());
            self.say(cx, format!("{line} Open it with File › Open…"));
        }
        let _ = window;
    }

    /// File › Find Missing Audio… (deeper recs 10): the Finder picks a folder to look in.
    pub(super) fn find_missing_audio(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.doc.is_none() || self.view_only(cx) { return; }
        let rx = cx.prompt_for_paths(gpui::PathPromptOptions { files: false, directories: true, multiple: false, prompt: Some("Look Here".into()) });
        let tl = self.timeline.clone();
        cx.spawn_in(window, async move |_, cx| {
            let Ok(Ok(Some(paths))) = rx.await else { return };
            let Some(folder) = paths.into_iter().next() else { return };
            let _ = tl.update(cx, |t, cx| t.find_missing(folder, cx));
        }).detach();
    }

    pub(super) fn show_in_finder(&self, cx: &mut Context<Self>) {
        match self.open_file(cx) {
            Some(f) => reveal(&f),
            None => self.say(cx, "This project has no folder yet."),
        }
    }
}

/// Shows a file in the Finder, selected (a Mac only).
pub(super) fn reveal_file(file: &Path) {
    #[cfg(feature = "native")]
    macshell::mac::reveal(file);
    #[cfg(not(feature = "native"))]
    let _ = file;
}

/// Shows the project's folder in the Finder (a Mac only).
fn reveal(file: &Path) {
    let dir = file.parent().unwrap_or(file);
    #[cfg(feature = "native")]
    macshell::mac::reveal(dir);
    #[cfg(not(feature = "native"))]
    let _ = dir;
}
