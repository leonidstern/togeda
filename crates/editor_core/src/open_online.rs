//! Open in Togeda for a project that isn't on this Mac (the listen view's togeda-bridge://open/p/<id>, a
//! collaborator's project shared with the person): the project and its comments as the api has them now, and their
//! plug-in settings, into a new folder in ~/Music/Togeda; the window then opens it and joins its rooms as any online
//! project (collab.rs). Its sounds come as for any online project (Download Originals). A project this Mac keeps
//! opens from its folder.
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use sync::api::SnapshotDoc;
use sync::Api;

/// The .togeda this Mac keeps for `id` in any of `roots`.
pub fn here(id: &str, roots: &[PathBuf]) -> Option<PathBuf> { crate::migrate::project_paths(roots).remove(&id.to_lowercase()) }

/// Fetches the online project into a new folder in `root`. `Err` is the sentence for the status line.
pub async fn fetch(api: &Api, id: &str, root: &Path) -> Result<PathBuf, String> {
    if !crate::share::is_uuid(id) { return Err("That link doesn't name a project.".into()); }
    let info = api.project(id).await.map_err(|e| format!("Couldn't open the project: {e}"))?;
    let doc = api.fetch_doc(id, SnapshotDoc::Project).await.map_err(|e| format!("Couldn't read the project: {e}"))?;
    let comments = api.fetch_doc(id, SnapshotDoc::Comments).await.ok();
    let mut plugins = BTreeMap::new();
    for h in crate::migrate::docs::state_hashes(&doc) {
        // Settings that don't come stay missing; the card says so when the plug-in loads.
        if let Ok(b) = api.fx_state(id, &h).await && project::audio::sha256_hex(&b) == h { plugins.insert(h, b); }
    }
    let name = if info.name.trim().is_empty() { "Project".to_string() } else { info.name.clone() };
    crate::migrate::docs::write_project(root, id, &name, &doc, comments.as_ref(), plugins).map_err(|e| format!("Couldn't keep the project on this Mac: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_project_here_is_found_by_its_id() {
        let tmp = tempfile::tempdir().unwrap();
        let f = crate::fixture::make_project(tmp.path(), "Night").unwrap().togeda;
        assert_eq!(here("00000000-0000-4000-8000-0000000000A2", &[tmp.path().to_path_buf()]), Some(f));
        assert_eq!(here("00000000-0000-4000-8000-0000000000ff", &[tmp.path().to_path_buf()]), None);
    }
}
