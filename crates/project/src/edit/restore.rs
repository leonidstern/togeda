//! Versions as marks in the song's history (web/src/arrange/localVersions.ts (deleted with the web editor) `songAt`, collab.ts `applyState`): the
//! project as it was at a version is a fork of the doc at that mark; Restore writes that state forward as new edits
//! (one undo step for the caller's `tx`), so history is never rewound.
use super::*;
use loro::VersionVector;

/// The song's version vector as hex (a `LocalVersion`'s `vv`).
pub fn vv_hex(doc: &LoroDoc) -> String {
    doc.oplog_vv().encode().iter().map(|b| format!("{b:02x}")).collect()
}
pub(crate) fn from_hex(h: &str) -> Option<Vec<u8>> {
    if h.len() % 2 != 0 { return None; }
    (0..h.len()).step_by(2).map(|i| u8::from_str_radix(h.get(i..i + 2)?, 16).ok()).collect()
}

/// `syncMap`: makes `live` hold what `target` holds, container by container (maps recurse, other containers are
/// written as their value), writing only what differs.
fn sync_map(live: &LoroMap, target: &LoroMap) -> Result<()> {
    let have: Vec<String> = live.keys().map(|k| k.to_string()).collect();
    for k in have { if target.get(&k).is_none() { live.delete(&k)?; } }
    let want: Vec<String> = target.keys().map(|k| k.to_string()).collect();
    for k in want {
        match target.get(&k) {
            Some(ValueOrContainer::Container(Container::Map(tm))) => {
                let child = match live.get(&k) { Some(ValueOrContainer::Container(Container::Map(m))) => m, _ => live.insert_container(&k, LoroMap::new())? };
                sync_map(&child, &tm)?;
            }
            Some(v) => {
                let v = v.get_deep_value();
                if live.get(&k).map(|x| x.get_deep_value()).as_ref() != Some(&v) { live.insert(&k, v)?; }
            }
            None => {}
        }
    }
    Ok(())
}

impl Editor {
    /// The song as it was at a version: a fork of its history there. Errors when this doc doesn't hold that version.
    pub fn song_at(&self, vv: &str) -> Result<LoroDoc> {
        self.doc.commit();
        let v = from_hex(vv).and_then(|b| VersionVector::decode(&b).ok()).ok_or_else(|| anyhow!("This version's mark can't be read."))?;
        if !self.doc.oplog_vv().includes_vv(&v) { return Err(anyhow!("This project doesn't have that version's edits.")); }
        self.doc.fork_at(&self.doc.vv_to_frontiers(&v)).map_err(|e| anyhow!("fork: {e}"))
    }

    /// Writes `target`'s state into this song as new edits (nothing is committed here: the caller's `tx` makes one
    /// undo step). What was made after the version is soft-deleted (CD-24), so concurrent edits stay restorable;
    /// what was deleted since comes back under its old id.
    pub fn apply_state(&mut self, target: &LoroDoc) -> Result<()> {
        let at = self.now();
        let gone = || lobj(vec![("by", LoroValue::from(self.user.as_str())), ("at", lnum(at))]);
        let doc = self.doc.clone();
        sync_map(&doc.get_map("meta"), &target.get_map("meta"))?;
        sync_map(&doc.get_map("markers"), &target.get_map("markers"))?;
        // Mix groups made since: read first, as syncMap drops them, then written back as deleted.
        let (mix, tmix) = (doc.get_map("mixGroups"), target.get_map("mixGroups"));
        let mut made_since = vec![];
        for k in mix.keys().map(|k| k.to_string()).collect::<Vec<_>>() {
            if tmix.get(&k).is_none() {
                if let Some(g) = getv(&mix, &k) { if let LoroValue::Map(m) = &g { if !truthy(m.get("deleted").cloned()) { made_since.push((k, g.clone())); } } }
            }
        }
        sync_map(&mix, &tmix)?;
        for (k, g) in made_since {
            if let LoroValue::Map(m) = g {
                let mut m = (*m).clone();
                m.insert("deleted".into(), LoroValue::Bool(true));
                mix.insert(&k, LoroValue::Map(m.into()))?;
            }
        }
        // Clips: made since → deleted; the version's → synced (and brought back by its `deleted: null`).
        let (clips, tclips) = (doc.get_map("clips"), target.get_map("clips"));
        for k in clips.keys().map(|k| k.to_string()).collect::<Vec<_>>() {
            if tclips.get(&k).is_none() {
                if let Some(ValueOrContainer::Container(Container::Map(m))) = clips.get(&k) { if !truthy(getv(&m, "deleted")) { m.insert("deleted", gone())?; } }
            }
        }
        for k in tclips.keys().map(|k| k.to_string()).collect::<Vec<_>>() {
            if let Some(ValueOrContainer::Container(Container::Map(tm))) = tclips.get(&k) {
                let live = match clips.get(&k) { Some(ValueOrContainer::Container(Container::Map(m))) => m, _ => clips.insert_container(&k, LoroMap::new())? };
                sync_map(&live, &tm)?;
            }
        }
        // Tracks and groups, in order, by their kept id (a redone track has a new tree id: `node`).
        let (tree, ttree) = (doc.get_tree("structure"), target.get_tree("structure"));
        let mut keep = std::collections::HashSet::new();
        fn place(ed: &Editor, tree: &LoroTree, ttree: &LoroTree, list: Vec<TreeID>, parent: TreeParentId, keep: &mut std::collections::HashSet<TreeID>) -> Result<()> {
            for (i, tn) in list.into_iter().enumerate() {
                let tdata = ttree.get_meta(tn)?;
                let key = getstr(&tdata, "id").unwrap_or_else(|| tn.to_string());
                let room = tree.children_num(parent).unwrap_or(0);
                let node = match ed.node(&key) {
                    Some(n) => n,
                    None => tree.create_at(parent, i.min(room))?,
                };
                keep.insert(node);
                sync_map(&tree.get_meta(node)?, &tdata)?;
                if tree.parent(node) != Some(parent) || ed.index_of(node) != i {
                    let room = tree.children_num(parent).unwrap_or(0);
                    tree.mov_to(node, parent, i.min(room.saturating_sub(if tree.parent(node) == Some(parent) { 1 } else { 0 })))?;
                }
                place(ed, tree, ttree, ttree.children(tn).unwrap_or_default(), TreeParentId::Node(node), keep)?;
            }
            Ok(())
        }
        place(self, &tree, &ttree, ttree.roots(), TreeParentId::Root, &mut keep)?;
        for n in tree.nodes() {
            if tree.is_node_deleted(&n).unwrap_or(true) || keep.contains(&n) { continue; }
            let d = tree.get_meta(n)?;
            if getstr(&d, "kind").as_deref() != Some("master") && !truthy(getv(&d, "deleted")) { d.insert("deleted", gone())?; }
        }
        self.fresh();
        Ok(())
    }
}
