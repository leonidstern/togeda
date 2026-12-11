//! File › Collect All and Save (#834, Leo 2026-12-10 "do like in live"; editor_core::collect): what the project uses
//! from outside its folder is looked for off the window's thread; nothing outside, it just saves and says so; else a
//! sheet lists it by where it is (a tick a group, sizes), and Collect and Save copies the ticked groups in, points the
//! project at the copies and saves. `togeda collect` does the same.
use super::*;
use crate::panels::ask::{AskEvent, AskSheet, Shape};
use editor_core::collect::{self as co, Source, Survey};

impl Shell {
    pub(super) fn collect_all_and_save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(doc) = self.doc.clone() else { return };
        if self.exporting() { return self.say(cx, "Wait for the export to finish, then Collect All and Save."); }
        if let Some(why) = doc.read(cx).edit.read_only() {
            return self.say(cx, format!("Can't collect into a read-only project ({why}). File › Save As… first, then Collect All and Save there."));
        }
        let (song, states) = { let d = doc.read(cx); ((*d.edit.song()).clone(), d.edit.plugin_states().clone()) };
        let folder = doc.read(cx).folder();
        let root = Library::projects_root();
        self.say(cx, "Looking for files the project uses outside its folder…");
        cx.spawn_in(window, async move |this, cx| {
            let sv = cx.background_spawn(async move { co::survey(&song, &states, &folder, Some(&root)) }).await;
            let _ = this.update_in(cx, |this, window, cx| this.collect_found(sv, window, cx));
        }).detach();
    }

    /// The survey's answer: nothing outside, save; else the sheet.
    fn collect_found(&mut self, sv: Survey, window: &mut Window, cx: &mut Context<Self>) {
        let mut left = vec![];
        if !sv.missing.is_empty() { left.push(format!("{} not found on this Mac (File › Find Missing Audio…)", project::util::plural(sv.missing.len(), "sound"))); }
        if !sv.left.is_empty() { left.push(format!("left as they are: {} (their settings aren't text Togeda can change)", sv.left.join(", "))); }
        if sv.items.is_empty() {
            let line = self.collect_save(co::Collected::default(), cx);
            return self.say(cx, if left.is_empty() { line } else { format!("{line} {}.", cap(&left.join("; "))) });
        }
        // The sheet says it now: the "Looking for…" line goes.
        self.say(cx, "");
        let groups = sv.groups();
        let ticks: Vec<(String, bool)> = groups.iter().map(|(s, n, b)| (format!("{}: {} ({})", s.words(), project::util::plural(*n, "file"), editor_core::save_as::size_words(*b)), true)).collect();
        let names: Vec<&str> = sv.items.iter().map(|i| i.what.as_str()).take(3).collect();
        let more = sv.items.len().saturating_sub(names.len());
        let mut message = format!("Copies these into the project's folder and points the project at the copies, then saves: {}{}.",
            names.join(", "), if more > 0 { format!(" and {more} more") } else { String::new() });
        if !left.is_empty() { message.push_str(&format!(" Not collected: {}.", left.join("; "))); }
        let shape = Shape::Ask { title: "Collect All and Save".into(), message, ok: "Collect and Save".into(), danger: false };
        let v = cx.new(|cx| AskSheet::new(shape, cx).with_ticks_set(ticks));
        let order: Vec<Source> = groups.iter().map(|g| g.0).collect();
        cx.subscribe_in(&v, window, move |this, v, ev: &AskEvent, window, cx| match ev {
            AskEvent::Cancel => this.close_sheet(window, cx),
            AskEvent::Yes => {
                let on: Vec<Source> = order.iter().enumerate().filter(|(i, _)| v.read(cx).ticked(*i)).map(|(_, s)| *s).collect();
                let items: Vec<co::Item> = sv.items.iter().filter(|i| on.contains(&i.source)).cloned().collect();
                let Some(doc) = this.doc.clone() else { return };
                let folder = doc.read(cx).folder();
                let r = doc.update(cx, |d, cx| {
                    let states = d.edit.plugin_states().clone();
                    let (done, parts) = co::collect(&mut d.edit.ed, &states, &folder, &items)?;
                    if !parts.is_empty() { d.edit.add_plugin_states(parts); d.edit.parts_changed = true; }
                    if done.settings > 0 { d.edit.dirty = true; d.changed(cx); }
                    anyhow::Ok(done)
                });
                match r {
                    Ok(done) => { let line = this.collect_save(done, cx); this.say(cx, line); this.close_sheet(window, cx); }
                    Err(e) => v.update(cx, |s, cx| s.set_error(&format!("Couldn't collect: {e}"), cx)),
                }
            }
            _ => {}
        }).detach();
        window.focus(&v.read(cx).focus_handle().clone(), cx);
        self.set_sheet(v.into(), cx);
        cx.notify();
    }

    /// Saves (File › Save's way) and words what was done.
    fn collect_save(&mut self, done: co::Collected, cx: &mut Context<Self>) -> String {
        let Some(doc) = self.doc.clone() else { return String::new() };
        let r = doc.update(cx, |d, _| d.edit.try_save());
        super::super::edited_dot(cx);
        match r {
            Ok(true) => done.line(),
            Ok(false) => "Collected, but not saved yet: an agent is writing this project. Save in a moment.".into(),
            Err(e) => format!("Collected, but {}", editor_core::edit::save_problem(&e)),
        }
    }
}

fn cap(s: &str) -> String { let mut c = s.chars(); c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default() }
