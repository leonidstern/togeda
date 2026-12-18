//! Copy and Paste of plug-ins with their settings (#930, Leo picked option 1): Cmd+C on cards picked in Track View
//! copies them as they are (editor_core::fx_copy), Cmd+V pastes after the last picked card, else at the chain's end;
//! Copy Plug-in and Paste Plug-in in the cards' and inserts' menus, Paste Plug-in in the track header's. The copy
//! lives in the Doc (one per project window); the system clipboard gets `fx_copy::MARKER`, so on the timeline Cmd+V
//! pastes plug-ins only while they are the last thing copied (clips write theirs, Finder files are paths).
use super::DevicePanel;
use crate::panels::state::{Doc, DocEvent};
use crate::kit::MenuItem;
use editor_core::fx_copy;
use gpui::{App, ClipboardItem, Context, Window};

impl Doc {
    /// Copies `units` of `track`'s chain as they are now; the line says what was copied. False when none is there.
    pub fn copy_fx(&mut self, track: &str, units: &[String], cx: &mut Context<Self>) -> bool {
        let Some(c) = fx_copy::find(&self.song, track).and_then(|t| fx_copy::of(self.editor(), t, units)) else { return false };
        cx.write_to_clipboard(ClipboardItem::new_string(fx_copy::MARKER.into()));
        self.last_step = Some(c.line.clone());
        self.fx_copy = Some(c);
        cx.emit(DocEvent::PluginsPicked);
        cx.notify();
        true
    }
    /// Plug-ins are the last thing copied (no clips or Finder files since).
    pub fn fx_copy_newest(&self, cx: &App) -> bool {
        self.fx_copy.is_some() && cx.read_from_clipboard().and_then(|c| c.text()).as_deref() == Some(fx_copy::MARKER)
    }
    /// Pastes the copied plug-ins into `to`'s chain after `after` (None: at its end), one Undo step ("Paste Plug-in",
    /// "Paste 3 Plug-ins"). Returns the new units, or why nothing was pasted (also the status line's words).
    pub fn paste_fx(&mut self, to: &str, after: Option<&str>, cx: &mut Context<Self>) -> Result<Vec<String>, String> {
        let r = self.paste_fx_inner(to, after, cx);
        if let Err(why) = &r { self.last_step = Some(why.clone()); cx.notify(); }
        r
    }
    fn paste_fx_inner(&mut self, to: &str, after: Option<&str>, cx: &mut Context<Self>) -> Result<Vec<String>, String> {
        if self.read_only || self.preview.is_some() { return Err(crate::panels::state::VIEW_ONLY.into()); }
        let c = self.fx_copy.clone().ok_or("Paste Plug-in: copy a plug-in first")?;
        let t = fx_copy::find(&self.song, to).cloned().ok_or("Paste Plug-in: that track was removed")?;
        if let Some(why) = fx_copy::refused(&c, &t) { return Err(why); }
        let at = fx_copy::after(&t, after);
        Ok(self.write(&fx_copy::step_name(&c), cx, |e| fx_copy::paste(e, &c, to, at)))
    }
}

/// Copy Plug-in and Paste Plug-in rows for a menu on `unit` of `track` (Paste goes after it), greyed while nothing is
/// copied. `copy` gets the units Copy takes (the picked cards when `unit` is among them); `done` runs after either.
pub fn menu_rows(doc: &gpui::Entity<Doc>, track: &str, unit: &str, copy: Vec<String>, done: impl Fn(&mut App, Option<Vec<String>>) + Clone + 'static, cx: &App) -> Vec<MenuItem> {
    let copied = doc.read(cx).fx_copy.is_some();
    let (d1, d2, t1, t2, u) = (doc.downgrade(), doc.downgrade(), track.to_string(), track.to_string(), unit.to_string());
    let done2 = done.clone();
    vec![
        MenuItem::new(if copy.len() > 1 { format!("Copy {} Plug-ins", copy.len()) } else { "Copy Plug-in".into() }, move |_: &mut Window, cx: &mut App| {
            d1.update(cx, |d, cx| { d.copy_fx(&t1, &copy, cx); }).ok();
            done(cx, None);
        }).command_key("Copy"),
        MenuItem::new("Paste Plug-in", move |_: &mut Window, cx: &mut App| {
            let made = d2.update(cx, |d, cx| d.paste_fx(&t2, Some(&u), cx).ok()).ok().flatten();
            done2(cx, made);
        }).disabled(!copied),
    ]
}

impl DevicePanel {
    /// Cmd+C (Edit › Copy) in Track View: the picked cards, in chain order. False when none is picked.
    pub(crate) fn copy_picked(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(t) = self.track(cx) else { return false };
        if self.sel.is_empty() { return false; }
        let units = self.sel.clone();
        self.doc.update(cx, |d, cx| d.copy_fx(&t.id, &units, cx))
    }
    /// Cmd+V (Edit › Paste) in Track View: after the last picked card in the chain, else at the chain's end; the pasted
    /// cards are picked. False when nothing is copied.
    pub(crate) fn paste_picked(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(t) = self.track(cx) else { return false };
        if self.doc.read(cx).fx_copy.is_none() { return false; }
        let last = fx_copy::order(&t, &self.sel).pop();
        if let Ok(made) = self.doc.update(cx, |d, cx| d.paste_fx(&t.id, last.as_deref(), cx)) { self.sel = made; }
        cx.notify();
        true
    }
    /// The picked cards count for Edit › Copy only while Track View has the keyboard: with the timeline's, Copy copies
    /// clips. Run on each frame and when the keyboard comes or goes.
    pub(crate) fn sync_picked(&mut self, window: &Window, cx: &mut Context<Self>) {
        let n = if self.focus.contains_focused(window, cx) { self.sel.len() } else { 0 };
        if self.doc.read(cx).fx_picked != n { self.doc.update(cx, |d, cx| { d.fx_picked = n; cx.emit(DocEvent::PluginsPicked); }); }
    }
}
