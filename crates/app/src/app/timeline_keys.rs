//! The key set follows the account (web keySet.ts: `togedaKeys` in the sign-in's user data): a pick is saved there
//! when someone is signed in, and the account's pick is taken once per launch when the app connects.
use super::Timeline;
use gpui::Context;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

static CHECKED: AtomicBool = AtomicBool::new(false);

impl Timeline {
    /// Saves a picked key set with the account (nothing happens without the app or a sign-in).
    pub(in crate::app) fn keep_keys_with_account(&self, set: crate::commands::KeySet) {
        let Some(live) = self.live() else { return };
        let (client, site) = (live.client.clone(), editor_core::share::Site::from_env());
        live.handle.spawn(async move {
            if let Some(s) = editor_core::share::session(&client, &site).await {
                let _ = sync::account::set_keys(&site.supabase, &site.supabase_key, &s.access_token, set.code()).await;
            }
        });
    }

    /// Once per launch, when the app is connected: the account's key set replaces this computer's when they differ.
    pub(in crate::app) fn take_account_keys(&mut self, cx: &mut Context<Self>) {
        let Some(live) = self.live() else { return };
        if CHECKED.swap(true, Ordering::SeqCst) { return; }
        let (client, site) = (live.client.clone(), editor_core::share::Site::from_env());
        let job = live.handle.spawn(async move {
            let s = editor_core::share::session(&client, &site).await?;
            tokio::time::timeout(Duration::from_secs(20), sync::account::keys(&site.supabase, &site.supabase_key, &s.access_token)).await.ok()?.ok()?
        });
        cx.spawn(async move |_, cx| {
            let Ok(Some(code)) = job.await else { return };
            let set = crate::commands::KeySet::from_code(&code);
            cx.update(|cx| if set != crate::commands::KeySet::saved() { crate::commands::use_keys(set, cx) });
        }).detach();
    }
}
