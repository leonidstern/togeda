//! File › Clean Up Project… (Leo 2026-12-03, lean folders recs 7 and 12; Pro Tools' Remove Unused): the folder's old
//! caches, unused audio, plug-in settings nothing names and bounces, with sizes; the ticked ones go to the Trash and
//! the settings leave the open file at once. `togeda clean` lists the same.
use super::*;
use crate::panels::alternatives::{AltEvent, AltSheet, Shape};
use project::clean::{self, Kind};
use std::{cell::RefCell, rc::Rc};

impl Shell {
    pub(super) fn clean_up_project(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(doc) = self.doc.clone() else { return };
        if self.export_cancel.is_some() { return; } // (an export's status keeps the sheet)
        if let Err(e) = doc.update(cx, |d, _| d.edit.flush()) { return self.say(cx, format!("Couldn't save the project first: {e}")); }
        let file = doc.read(cx).edit.path.clone();
        let main = clean_root(&file);
        // The sheet at once, "Checking…" while the folder is looked through off the window's thread (Leo 2026-12-05,
        // pick 3 of the monkey's real-project round: 730 ms before anything showed, reading every version for the
        // audio Undo could still bring back). What was found is kept until the project changes.
        // The key: the open file's state and every `.togeda` the survey reads (an alternative saved meanwhile).
        let key = format!("{}|{:?}|{}", file.display(), doc.read(cx).edit.ed.doc.oplog_frontiers(), project::inuse::files_stamp(&main));
        let kept = self.clean_kept.as_ref().filter(|(k, _)| *k == key).map(|(_, v)| v.clone());
        let found: Rc<RefCell<Vec<clean::Item>>> = Rc::new(RefCell::new(kept.clone().unwrap_or_default()));
        let shape = Shape::Ask { title: "Clean Up Project".into(), message: "Checking the project's folder…".into(), ok: "Move to Trash".into(), danger: false };
        let v = cx.new(|cx| AltSheet::new(shape, cx).checking());
        let (f2, file2, main2) = (found.clone(), file.clone(), main.clone());
        cx.subscribe_in(&v, window, move |this, v, ev: &AltEvent, window, cx| match ev {
            AltEvent::Cancel => this.close_sheet(window, cx),
            AltEvent::Yes => {
                let mut items = f2.borrow().clone();
                for (n, i) in items.iter_mut().enumerate() { i.ticked = v.read(cx).ticked(n); }
                let mut said = vec![];
                // A sound something uses now (saved since the list was made) stays, whatever the list said.
                match clean::untick_used(&main2, &mut items) {
                    Ok(kept) if !kept.is_empty() => said.push(format!("kept {} now in use", kept.join(", "))),
                    Ok(_) => {}
                    Err(e) => { this.clean_kept = None; return v.update(cx, |s, cx| s.set_error(&format!("Couldn't check what the project uses: {e}"), cx)); }
                }
                match clean::trash(&items) {
                    Ok(gone) if !gone.is_empty() => said.insert(0, format!("Moved {} to the Trash", gone.len())),
                    Ok(_) => {}
                    Err(e) => { this.clean_kept = None; return v.update(cx, |s, cx| s.set_error(&format!("Couldn't move to the Trash: {e}"), cx)); }
                }
                if items.iter().any(|i| i.ticked && i.kind == Kind::UnusedSettings) {
                    let drop = project::read_parts(&file).and_then(|p| clean::unused_settings(&p)).unwrap_or_default();
                    match doc.update(cx, |d, _| d.edit.drop_plugin_states(&drop)) {
                        Ok(n) if n > 0 => said.push(format!("dropped {n} plug-in settings nothing used")),
                        Ok(_) => {}
                        Err(e) => return v.update(cx, |s, cx| s.set_error(&format!("Couldn't save the project: {e}"), cx)),
                    }
                }
                this.clean_kept = None; // the folder changed
                let freed: u64 = items.iter().filter(|i| i.ticked).map(|i| i.bytes).sum();
                this.say(cx, if said.is_empty() { "Nothing was ticked: nothing moved.".to_string() } else { format!("{}: {} freed.", said.join(", "), clean::size_words(freed)) });
                this.close_sheet(window, cx);
            }
            _ => {}
        }).detach();
        window.focus(&v.read(cx).focus_handle().clone(), cx);
        self.set_sheet(v.clone().into(), cx);
        cx.notify();
        if let Some(items) = kept { return self.clean_found(&v, Ok(items), cx); }
        cx.spawn(async move |this, cx| {
            // Another file's settings (an alternative's) wait for that file's own window.
            let r = cx.background_spawn(async move {
                clean::survey(&main).map(|v| v.into_iter().filter(|i| i.kind != Kind::UnusedSettings || i.path == file2).collect::<Vec<_>>())
            }).await;
            let _ = this.update(cx, |this, cx| {
                if let Ok(items) = &r { this.clean_kept = Some((key, items.clone())); *found.borrow_mut() = items.clone(); }
                this.clean_found(&v, r.map_err(|e| e.to_string()), cx);
            });
        }).detach();
    }

    /// The survey's answer into the open Clean Up Project sheet: its list, or the sheet closes and says why.
    fn clean_found(&mut self, v: &Entity<AltSheet>, r: Result<Vec<clean::Item>, String>, cx: &mut Context<Self>) {
        // Closed (or replaced) meanwhile: nothing to fill.
        if !self.sheet.as_ref().is_some_and(|s| s.entity_id() == v.entity_id()) { return; }
        let items = match r {
            Ok(i) => i,
            Err(e) => { self.put_away_sheet(cx); return self.say(cx, format!("Couldn't look through the project's folder: {e}")); }
        };
        // Nothing to clean: the sheet says so and stays for Cancel, rather than shut a moment after it opened (the
        // monkey's flicker check on o11 Spot, 2026-12-05).
        if items.is_empty() {
            return v.update(cx, |s, cx| s.set_nothing("Checked the project's folder: everything in it is used.".into(), cx));
        }
        let total: u64 = items.iter().map(|i| i.bytes).sum();
        let ticks = items.iter().map(|i| (format!("{} ({})", i.what, clean::size_words(i.bytes)), i.ticked)).collect();
        let message = format!("Checked the project's folder: {} the project doesn't need. Ticked items go to the Trash; bounces are yours, tick them to remove them.", clean::size_words(total));
        v.update(cx, |s, cx| s.set_found(message, ticks, cx));
    }
}

/// The Main's folder of the project file `file` (an alternative's is `<Main>/Alternatives/<name>/<name>.togeda`).
fn clean_root(file: &Path) -> PathBuf {
    let dir = file.parent().unwrap_or(Path::new(".")).to_path_buf();
    match dir.parent() {
        Some(alts) if alts.file_name().is_some_and(|n| n == "Alternatives") => alts.parent().unwrap_or(&dir).to_path_buf(),
        _ => dir,
    }
}
