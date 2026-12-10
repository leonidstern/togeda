//! The shell's side of the small sheets (`panels::ask`) and of opening another project file in the next window: where
//! the playhead, the view, the loop and playing stood are handed to that window (`editor_core::spot::Spot`), so the
//! same bar plays in each.
use super::*;
use crate::panels::ask::{AskEvent, AskSheet, Shape};
use gpui::Focusable;

/// Asks Togeda to open `file` (the save question first, if the project has unsaved edits). False without the app shell.
pub(super) fn open_project(file: &Path, cx: &App) -> bool {
    #[cfg(feature = "native")]
    { super::super::native_menus::open_project(cx, file.to_path_buf()) }
    #[cfg(not(feature = "native"))]
    { let _ = (file, cx); false }
}

impl Shell {
    pub(super) fn show_ask(&mut self, shape: Shape, window: &mut Window, cx: &mut Context<Self>, on: impl Fn(&mut Self, Entity<AskSheet>, &AskEvent, &mut Window, &mut Context<Self>) + 'static) {
        self.show_ask_ticks(shape, &[], window, cx, on)
    }

    /// `show_ask` with tickboxes under a name (`AskSheet::ticked`).
    pub(super) fn show_ask_ticks(&mut self, shape: Shape, ticks: &[&str], window: &mut Window, cx: &mut Context<Self>, on: impl Fn(&mut Self, Entity<AskSheet>, &AskEvent, &mut Window, &mut Context<Self>) + 'static) {
        let v = cx.new(|cx| AskSheet::new(shape, cx).with_ticks(ticks));
        cx.subscribe_in(&v, window, move |this, v, ev: &AskEvent, window, cx| match ev {
            AskEvent::Cancel => this.close_sheet(window, cx),
            ev => on(this, v.clone(), ev, window, cx),
        }).detach();
        let focus = match v.read(cx).name_field() { Some(f) => f.read(cx).focus_handle(cx), None => v.read(cx).focus_handle().clone() };
        window.focus(&focus, cx);
        self.set_sheet(v.into(), cx);
        cx.notify();
    }

    /// A clean copy went online and is a project on this Mac (`editor_core::share_copy`): the window, which now holds
    /// "<Name> (before sharing)", opens the copy at the same spot.
    pub(super) fn moved_to_copy(&mut self, placed: &editor_core::share_copy::Placed, online: &str, cx: &mut Context<Self>) {
        #[cfg(feature = "native")]
        if let Some(doc) = self.doc.clone() { let path = doc.read(cx).edit.path.clone(); super::super::native::set_open(Some(path), Some(doc), cx); }
        if let Some((browser, _, _)) = &self.panels {
            browser.read(cx).library().update(cx, |l, cx| { l.projects = Library::scan_all(); cx.notify(); });
        }
        let spot = self.timeline.read(cx).spot(placed.file.clone());
        spot.hand_over();
        if open_project(&placed.file, cx) { self.say(cx, placed.line(online)); } else { self.say(cx, placed.where_line(online)); }
    }
}

impl Timeline {
    /// Where the playhead, the view and the loop stand, for the window that opens `to`.
    pub(super) fn spot(&self, to: PathBuf) -> editor_core::spot::Spot {
        editor_core::spot::Spot { to, playhead: self.position(), x_beats: self.view.x_beats, y_px: self.view.y_px as f64, ppb: self.view.ppb,
            playing: self.want_playing, looped: self.looped.to_json() }
    }
}
