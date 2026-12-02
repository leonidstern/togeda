//! File › Alternatives…, New Alternative…, Use as Main, Bring Tracks to Main…, Rename Alternative… and Delete
//! Alternative… (web main.tsx altItems; `editor_core::alternatives` does the work on the folder). The window shows one
//! project, so opening another alternative is what File › Open does: Togeda opens again on it. Where the playhead, the
//! view, the loop and playing stood are handed to that next window (`Spot`), so the same bar plays in each.
use super::*;
use crate::panels::alternatives::{AltEvent, AltSheet, Shape};
use editor_core::alternatives as alt;
use gpui::Focusable;

/// Asks Togeda to open `file` (the save question first, if the project has unsaved edits). False without the app shell.
pub(super) fn open_project(file: &Path, cx: &App) -> bool {
    #[cfg(feature = "native")]
    { super::super::native_menus::open_project(cx, file.to_path_buf()) }
    #[cfg(not(feature = "native"))]
    { let _ = (file, cx); false }
}

impl Shell {
    pub(super) fn alt_file(&self, cx: &App) -> Option<PathBuf> { self.doc.as_ref().map(|d| d.read(cx).edit.path.clone()) }

    pub(super) fn show_alt(&mut self, shape: Shape, window: &mut Window, cx: &mut Context<Self>, on: impl Fn(&mut Self, Entity<AltSheet>, &AltEvent, &mut Window, &mut Context<Self>) + 'static) {
        self.show_alt_ticks(shape, &[], window, cx, on)
    }

    /// `show_alt` with tickboxes under a name (`AltSheet::ticked`).
    pub(super) fn show_alt_ticks(&mut self, shape: Shape, ticks: &[&str], window: &mut Window, cx: &mut Context<Self>, on: impl Fn(&mut Self, Entity<AltSheet>, &AltEvent, &mut Window, &mut Context<Self>) + 'static) {
        let v = cx.new(|cx| AltSheet::new(shape, cx).with_ticks(ticks));
        cx.subscribe_in(&v, window, move |this, v, ev: &AltEvent, window, cx| match ev {
            AltEvent::Cancel => this.close_sheet(window, cx),
            ev => on(this, v.clone(), ev, window, cx),
        }).detach();
        let focus = match v.read(cx).name_field() { Some(f) => f.read(cx).focus_handle(cx), None => v.read(cx).focus_handle().clone() };
        window.focus(&focus, cx);
        self.set_sheet(v.into(), cx);
        cx.notify();
    }

    /// Opens `file` in the next window, from the spot this one stands at; `bring` makes it offer that project's tracks.
    fn open_alt(&mut self, file: PathBuf, bring: Option<PathBuf>, cx: &mut Context<Self>) {
        let Some(doc) = self.doc.clone() else { return };
        if let Err(e) = doc.update(cx, |d, _| d.edit.flush()) { return self.say(cx, format!("Couldn't save the project first: {e}")); }
        let spot = self.timeline.read(cx).spot(file.clone(), bring);
        spot.hand_over();
        if !open_project(&file, cx) { self.say(cx, format!("Open {} with File › Open…", file.display())); }
    }

    /// A clean copy went online and is a project on this Mac (`editor_core::share_copy`): the window, which now holds
    /// "<Name> (before sharing)", opens the copy the way an alternative opens.
    pub(super) fn moved_to_copy(&mut self, placed: &editor_core::share_copy::Placed, online: &str, cx: &mut Context<Self>) {
        #[cfg(feature = "native")]
        if let Some(doc) = self.doc.clone() { let path = doc.read(cx).edit.path.clone(); super::super::native::set_open(Some(path), Some(doc), cx); }
        if let Some((browser, _, _)) = &self.panels {
            browser.read(cx).library().update(cx, |l, cx| { l.projects = Library::scan_all(); cx.notify(); });
        }
        let spot = self.timeline.read(cx).spot(placed.file.clone(), None);
        spot.hand_over();
        if open_project(&placed.file, cx) { self.say(cx, placed.line(online)); } else { self.say(cx, placed.where_line(online)); }
    }

    /// File › Alternatives…: Main and each alternative; one picked opens.
    pub(super) fn open_alternatives(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(file) = self.alt_file(cx) else { return };
        let list = alt::list(&file);
        self.show_alt(Shape::List(list), window, cx, |this, _, ev, window, cx| {
            if let AltEvent::Open(f) = ev {
                this.close_sheet(window, cx);
                let here = this.alt_file(cx).is_some_and(|h| std::fs::canonicalize(&h).ok() == std::fs::canonicalize(f).ok());
                if !here { this.open_alt(f.clone(), None, cx); }
            }
        });
    }

    pub(super) fn new_alternative(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(file) = self.alt_file(cx) else { return };
        let text = alt::free_name(&file, "Alternative");
        self.show_alt(Shape::Name { title: "New Alternative".into(), ok: "Make".into(), text }, window, cx, |this, sheet, ev, window, cx| {
            let AltEvent::Name(name) = ev else { return };
            let Some(doc) = this.doc.clone() else { return };
            match doc.update(cx, |d, _| alt::create(&mut d.edit, name)) {
                Ok((made, file)) => {
                    let main = alt::list(&file).first().map(|e| e.name.clone()).unwrap_or_default();
                    this.say(cx, format!("Made the alternative “{made}”. Edits there leave “{main}” as it was."));
                    this.close_sheet(window, cx);
                    this.open_alt(file, None, cx);
                }
                Err(e) => sheet.update(cx, |s, cx| s.set_error(&format!("Couldn't make the alternative: {e}"), cx)),
            }
        });
    }

    pub(super) fn use_as_main(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(file) = self.alt_file(cx) else { return };
        if !alt::is_alternative(&file) { return self.say(cx, "Open an alternative to use it as Main."); }
        let name = alt::current_name(&file);
        let message = format!("The Main becomes this alternative. What it was now stays as the alternative “Main before {name}”.");
        self.show_alt(Shape::Ask { title: format!("Use “{name}” as Main?"), message, ok: "Use as Main".into(), danger: false }, window, cx, |this, sheet, ev, window, cx| {
            if !matches!(ev, AltEvent::Yes) { return; }
            let Some(doc) = this.doc.clone() else { return };
            match doc.update(cx, |d, _| { let me = d.user.clone(); alt::use_as_main(&mut d.edit, &me) }) {
                Ok(used) => {
                    this.say(cx, alt::used_line(&used));
                    this.close_sheet(window, cx);
                    this.open_alt(used.main_file, None, cx);
                }
                Err(e) => sheet.update(cx, |s, cx| s.set_error(&format!("Couldn't use the alternative as Main: {e} Nothing changed in the Main."), cx)),
            }
        });
    }

    /// Bring Tracks to Main…: the Main opens with this alternative's tracks to pick (Import Tracks' sheet).
    pub(super) fn bring_to_main(&mut self, cx: &mut Context<Self>) {
        let Some(file) = self.alt_file(cx) else { return };
        if !alt::is_alternative(&file) { return self.say(cx, "Open an alternative to bring its tracks to the Main."); }
        let Some(main) = alt::list(&file).into_iter().find(|e| e.main) else { return };
        self.open_alt(main.file, Some(file), cx);
    }

    /// The window opened for Bring Tracks to Main…: the tracks of `from` to pick.
    pub(super) fn bring_tracks_from(&mut self, from: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        self.show_pick(from, window, cx);
    }

    pub(super) fn rename_alternative(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(file) = self.alt_file(cx) else { return };
        if !alt::is_alternative(&file) { return self.say(cx, "Main keeps the project's name; open an alternative to rename it."); }
        let text = alt::current_name(&file);
        self.show_alt(Shape::Name { title: "Rename Alternative".into(), ok: "Rename".into(), text: text.clone() }, window, cx, move |this, sheet, ev, window, cx| {
            let AltEvent::Name(name) = ev else { return };
            if *name == text { return this.close_sheet(window, cx); }
            let Some(doc) = this.doc.clone() else { return };
            match doc.update(cx, |d, _| alt::rename(&mut d.edit, name)) {
                Ok(now) => {
                    #[cfg(feature = "native")]
                    { let path = doc.read(cx).edit.path.clone(); super::super::native::set_open(Some(path), Some(doc.clone()), cx); }
                    if let Some((browser, _, _)) = &this.panels {
                        browser.read(cx).library().update(cx, |l, cx| { l.reload_projects(); cx.notify(); });
                    }
                    this.say(cx, format!("Renamed to “{now}”."));
                    this.close_sheet(window, cx);
                }
                Err(e) => sheet.update(cx, |s, cx| s.set_error(&format!("Couldn't rename it: {e}"), cx)),
            }
        });
    }

    pub(super) fn delete_alternative(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(file) = self.alt_file(cx) else { return };
        if !alt::is_alternative(&file) { return self.say(cx, "Open an alternative to delete it."); }
        let name = alt::current_name(&file);
        let message = "Its folder moves to Alternatives/.Trash inside the project; nothing is erased, and moving it back restores it. The Main opens.".to_string();
        self.show_alt(Shape::Ask { title: format!("Delete the alternative “{name}”?"), message, ok: "Move to Trash".into(), danger: true }, window, cx, |this, sheet, ev, window, cx| {
            if !matches!(ev, AltEvent::Yes) { return; }
            let Some(doc) = this.doc.clone() else { return };
            match doc.update(cx, |d, _| alt::delete(&mut d.edit)) {
                Ok(main) => {
                    this.say(cx, "Moved the alternative to the project's Alternatives/.Trash.");
                    this.close_sheet(window, cx);
                    this.open_alt(main, None, cx);
                }
                Err(e) => sheet.update(cx, |s, cx| s.set_error(&format!("Couldn't delete it: {e}"), cx)),
            }
        });
    }

    /// A window opened by `open_alt`: where the last one stood, and the tracks it asked to bring.
    pub(in crate::app) fn resume_alt(&mut self, from: Option<PathBuf>, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(from) = from { self.bring_tracks_from(from, window, cx); }
    }
}

impl Timeline {
    /// Where the playhead, the view and the loop stand, for the window that opens `to`.
    pub(super) fn spot(&self, to: PathBuf, bring_from: Option<PathBuf>) -> alt::Spot {
        alt::Spot { to, playhead: self.position(), x_beats: self.view.x_beats, y_px: self.view.y_px as f64, ppb: self.view.ppb,
            playing: self.want_playing, looped: self.looped.to_json(), bring_from }
    }
}
