//! A template made from another project (`togeda new --from`): model.ts copyTracksFrom with the range [0, 0], so
//! tracks, groups, returns' routing and mixer settings come, but no clips and no automation. Plug-ins and takes
//! aren't carried over here: `copy_template_tracks` says so instead of leaving them out.
use super::*;
use std::collections::{HashMap, HashSet};

impl Editor {
    fn template_node(&mut self) -> TreeID {
        let n = self.tree().create(TreeParentId::Root).expect("create a node");
        self.data(n).insert("id", n.to_string()).unwrap();
        n
    }

    /// Copies every clip-holding track of `src` (with the groups they are in) into this project, in order, with
    /// their mixer settings, sends to returns of the same name, outputs and inputs. Returns an error naming what a
    /// template of this project would need that isn't ported.
    pub fn copy_template_tracks(&mut self, src: &Editor) -> Result<()> {
        let ss = src.song();
        let byid: HashMap<&str, &Track> = ss.tracks.iter().map(|t| (t.id.as_str(), t)).collect();
        let wanted: Vec<&Track> = ss.tracks.iter().filter(|t| holds_clips(Some(t))).collect();
        let mut group_ids: Vec<String> = vec![];
        for t in &wanted {
            let mut chain: Vec<String> = vec![];
            let mut p = t.parent.clone();
            while let Some(g) = p { chain.insert(0, g.clone()); p = byid.get(g.as_str()).and_then(|x| x.parent.clone()); }
            for g in chain { if !group_ids.contains(&g) { group_ids.push(g); } }
        }
        let order: Vec<String> = group_ids.iter().cloned().chain(wanted.iter().map(|t| t.id.clone())).collect();
        // What isn't carried over.
        for sid in &order {
            let Some(t) = byid.get(sid.as_str()) else { continue };
            if !t.fx.is_empty() || !t.racks.is_empty() { return Err(anyhow!("{}: a template with plug-ins isn't ported to the Rust CLI yet", t.name)); }
            if !t.lanes.is_empty() || !t.comps.is_empty() { return Err(anyhow!("{}: a template with takes isn't ported to the Rust CLI yet", t.name)); }
        }
        let here = self.song();
        let mut names: HashSet<String> = here.tracks.iter().map(|t| t.name.clone()).collect();
        let mut copied: HashMap<String, String> = HashMap::new();
        let mut made: Vec<(String, TreeID)> = vec![];
        let mut prev: Option<TreeID> = None;
        for sid in &order {
            let (Some(t), Some(from_node)) = (byid.get(sid.as_str()), src.node(sid)) else { continue };
            let node = self.template_node();
            let to = self.data(node);
            let from = src.data(from_node);
            for k in from.keys() {
                let k = k.to_string();
                if matches!(k.as_str(), "id" | "name" | "deleted" | "protect" | "out" | "in" | "mix" | "vcaOf") || k.starts_with("send:") { continue; }
                if k.starts_with("fx:") || k.starts_with("rack:") || k.starts_with("lane:") || k.starts_with("comp:") || k.starts_with("cmp:") {
                    if k.starts_with("fx:") && matches!(from.get(&k), Some(ValueOrContainer::Container(Container::Map(m))) if truthy(getv(&m, "deleted"))) { continue; }
                    return Err(anyhow!("{}: a template with plug-ins or takes isn't ported to the Rust CLI yet", t.name));
                }
                if let Some(ValueOrContainer::Value(v)) = from.get(&k) { to.insert(&k, v).unwrap(); }
            }
            let mut n = t.name.clone();
            let mut i = 2;
            while names.contains(&n) { n = format!("{} {i}", t.name.chars().take(58).collect::<String>()); i += 1; }
            names.insert(n.clone());
            to.insert("name", n.as_str()).unwrap();
            let pnode = t.parent.as_ref().and_then(|p| copied.get(p)).and_then(|p| self.node(p));
            if let Some(p) = pnode {
                let len = self.tree().children(TreeParentId::Node(p)).map_or(0, |c| c.len());
                let _ = self.tree().mov_to(node, TreeParentId::Node(p), len);
            } else {
                if let Some(pv) = prev { let _ = self.tree().mov_after(node, pv); }
                prev = Some(node);
            }
            copied.insert(sid.clone(), node.to_string());
            made.push((sid.clone(), node));
        }
        // Where each plays, now that every copy has its id.
        let src_returns: Vec<&Track> = ss.returns.iter().collect();
        let here_returns: Vec<(String, String)> = self.song().returns.iter().map(|r| (r.id.clone(), r.name.clone())).collect();
        let return_for = |rid: &str| -> Option<String> {
            let r = src_returns.iter().find(|x| x.id == rid)?;
            here_returns.iter().find(|x| x.1 == r.name).map(|x| x.0.clone())
        };
        for (sid, node) in &made {
            let d = self.data(*node);
            let from = src.data(src.node(sid).expect("a copied node exists"));
            for k in from.keys() {
                let k = k.to_string();
                let Some(rid) = k.strip_prefix("send:") else { continue };
                if let (Some(to), Some(ValueOrContainer::Value(v))) = (return_for(rid), from.get(&k)) { d.insert(&format!("send:{to}"), v).unwrap(); }
            }
            let t = byid[sid.as_str()];
            let out = match t.out.as_deref() {
                None | Some("") => None,
                Some(o) if o == MAIN_OUT => Some(MAIN_OUT.to_string()),
                Some(o) => copied.get(o).cloned().or_else(|| return_for(o)),
            };
            if let Some(o) = out { d.insert("out", o.as_str()).unwrap(); }
            let input = match t.input.as_deref() {
                Some(i) if copied.contains_key(i) => Some(copied[i].clone()),
                Some(i) if i == "mic" || i.starts_with("hw:") => Some(i.to_string()),
                _ => None,
            };
            if let Some(i) = input { d.insert("in", i.as_str()).unwrap(); }
        }
        // Automation: a lane's value at the start, as two points there (the range [0, 0] of a template).
        for (sid, node) in &made {
            for l in ss.auto_lanes.iter().filter(|l| &l.node == sid && !l.pts.is_empty()) {
                let v = auto_value_at(&l.pts, &l.target, 0.0);
                for _ in 0..2 {
                    let nid = self.new_id();
                    let at = 0.0 - self.shift_of(&nid);
                    self.doc.get_map("autoPts").insert(&nid, llist(vec![LoroValue::from(format!("{}/{}", node, l.target).as_str()), lnum(at), lnum(v), lnum(0.0)])).unwrap();
                }
            }
        }
        // The files list: the audio's names come with the tracks' clips.
        let mut blobs: HashSet<&str> = HashSet::new();
        for c in &ss.clips { if let Some(b) = &c.blob { if copied.contains_key(&c.span.t) { blobs.insert(b.as_str()); } } }
        for f in &ss.files { if !f.deleted && blobs.contains(f.hash.as_str()) { self.add_file(&f.hash, &f.name, f.frames, None, false); } }
        self.commit();
        Ok(())
    }
}

fn db_to_pos(db: f64) -> f64 { if db <= -60.0 { 0.0 } else if db >= 0.0 { 0.8 + (db.min(6.0) / 6.0) * 0.2 } else { 0.8 * (1.0 + db / 60.0) } }
fn pos_to_db(p: f64) -> f64 { if p <= 0.001 { -60.0 } else if p >= 0.8 { ((p - 0.8) / 0.2) * 6.0 } else { (p / 0.8 - 1.0) * 60.0 } }
/// model.ts autoValueAt: a lane's value at a tick (dB lanes blend along the fader's own curve).
pub(super) fn auto_value_at(pts: &[AutoPt], target: &str, tick: f64) -> f64 {
    if pts.is_empty() { return 0.0; }
    let (mut lo, mut hi) = (0usize, pts.len());
    while lo < hi { let m = (lo + hi) >> 1; if pts[m].tick <= tick { lo = m + 1; } else { hi = m; } }
    if lo == 0 { return pts[0].v; }
    if lo == pts.len() { return pts[lo - 1].v; }
    let (a, b) = (&pts[lo - 1], &pts[lo]);
    let u = (tick - a.tick) / (b.tick - a.tick);
    if target != "vol" { return a.v + (b.v - a.v) * u; }
    let (pa, pb) = (db_to_pos(a.v), db_to_pos(b.v));
    pos_to_db(pa + (pb - pa) * u)
}
