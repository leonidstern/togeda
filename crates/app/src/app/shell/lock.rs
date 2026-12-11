//! File › Lock to This Mac and Copy Link for Agent (web Browser.tsx lock / copy-agent-link, songFolder.ts lockProject;
//! `editor_core::mac_lock` and `agentlink` hold the logic). The app keeps the lock in song-folders.json; Copy Link
//! puts the link and a line on what to run on the clipboard.
use super::*;
use editor_core::{agentlink, mac_lock};

impl Shell {
    fn project_id(&self, cx: &App) -> Option<String> { self.doc.as_ref().and_then(|d| d.read(cx).edit.project_id().map(String::from)) }

    /// Locks (`want`) or unlocks the project: the app is asked, and the status line says how it stands now.
    pub(super) fn lock_to_this_mac(&mut self, want: bool, cx: &mut Context<Self>) {
        let id = self.project_id(cx);
        self.lock_id(id.as_deref(), want, cx);
    }

    /// Lock to This Mac / Unlock from This Mac for the project with this id (the open one, or one of the list).
    pub(super) fn lock_id(&mut self, id: Option<&str>, want: bool, cx: &mut Context<Self>) {
        let project = match mac_lock::plan(id) {
            Ok(x) => x,
            Err(e) => return self.say(cx, e),
        };
        let Some(live) = self.timeline.read(cx).live() else { return self.say(cx, crate::panels::audio::needs_engine("Lock to This Mac")) };
        let shared = self.timeline.read(cx).shared.clone();
        cx.spawn(async move |_, _| {
            let l = live.clone();
            let done = live.handle.spawn(async move { l.client.song_lock(&project, want).await }).await;
            *shared.status.lock().unwrap() = match done {
                Ok(Ok(locked)) => mac_lock::said(locked).to_string(),
                Ok(Err(e)) => format!("Couldn't change the lock: {e}"),
                Err(e) => format!("Couldn't change the lock: {e}"),
            };
        }).detach();
    }

    /// Copies the project's link for agents.
    pub(super) fn copy_link_for_agent(&mut self, cx: &mut Context<Self>) {
        let (Some(id), Some(doc)) = (self.project_id(cx), self.doc.clone()) else { return self.say(cx, "This project has no link for agents yet.") };
        let name = doc.read(cx).name().to_string();
        let here = mac_lock::has_folder(&editor_core::session::default_data_dir(), &id);
        if let Some(folder) = doc.read(cx).path().parent() { agentlink::write_agents_md(folder); }
        cx.write_to_clipboard(gpui::ClipboardItem::new_string(agentlink::text(&id, &name, here)));
        self.say(cx, "Copied the link for agents.");
    }
}
