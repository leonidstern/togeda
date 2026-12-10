//! Tracks: creation, order, groups, routing and the mixer fields (model.ts "Editing" tracks).
use super::*;
use loro::{LoroValue, TreeID, TreeParentId};

#[derive(Default, Clone)]
pub struct TrackFields { pub name: Option<String>, pub volume_db: Option<f64>, pub pan: Option<f64>, pub mute: Option<bool>, pub color: Option<i64> }

fn name_taken(s: &Song, name: &str) -> bool {
    s.tracks.iter().chain(s.returns.iter()).any(|t| t.name.to_lowercase() == name.to_lowercase())
}
/// "Audio 6": `prefix` and the first number from `from` on that no track or return is named (New Audio Track counts
/// its kind's tracks + 1, Cmd+G the groups + 1; a deleted "Audio 3" never makes a second "Audio 6").
pub fn numbered_name(s: &Song, prefix: &str, from: usize) -> String {
    (from.max(1)..).map(|k| format!("{prefix} {k}")).find(|n| !name_taken(s, n)).unwrap()
}
/// New Audio Track / New MIDI Track's name: "Audio N" or "MIDI N", counting that kind's tracks, the first free from there.
pub fn new_track_name(s: &Song, midi: bool) -> String {
    numbered_name(s, if midi { "MIDI" } else { "Audio" }, s.tracks.iter().filter(|t| t.midi == midi && t.kind == "audio").count() + 1)
}
/// Cmd+G's name: "Group N", counting the groups, the first free from there.
pub fn new_group_name(s: &Song) -> String { numbered_name(s, "Group", s.tracks.iter().filter(|t| t.group).count() + 1) }
/// The name a new track gets: itself when free, else the next free number ("Kick" gives "Kick 2", then "Kick 3").
/// Names count as taken whatever their case, so one name finds one track.
pub fn free_track_name(s: &Song, name: &str) -> String {
    if !name_taken(s, name) { return name.to_string(); }
    match name.rsplit_once(' ').and_then(|(b, n)| n.parse::<usize>().ok().filter(|k| *k >= 2 && !b.is_empty()).map(|k| (b, k + 1))) {
        Some((base, k)) => numbered_name(s, base, k),
        None => numbered_name(s, name, 2),
    }
}
/// A new return's name: "Return A" to "Return D", the first letter no return has.
pub fn free_return_name(s: &Song) -> String {
    let name = ["A", "B", "C", "D"].iter().map(|l| format!("Return {l}")).find(|n| !s.returns.iter().any(|r| r.name.to_lowercase() == n.to_lowercase())).unwrap_or_else(|| "Return".into());
    free_track_name(s, &name)
}

impl Editor {
    fn new_node(&mut self) -> TreeID {
        let n = self.tree().create(TreeParentId::Root).expect("create a node");
        self.data(n).insert("id", n.to_string()).unwrap();
        n
    }
    fn base_fields(&self, d: &LoroMap, kind: &str, name: &str, color: i64) {
        d.insert("kind", kind).unwrap();
        d.insert("name", name).unwrap();
        d.insert("color", LoroValue::I64(color)).unwrap();
        d.insert("volumeDb", LoroValue::I64(0)).unwrap();
        d.insert("pan", LoroValue::I64(0)).unwrap();
        d.insert("mute", false).unwrap();
    }

    /// A new audio track, at the end or right after track `after`. Returns its id.
    pub fn add_track(&mut self, name: &str, color: Option<i64>, after: Option<&str>) -> String {
        let node = self.new_node();
        let count = self.count_tracks() + 1; // the model counts after the new node exists, kindless as it is
        if let Some(prev) = after.and_then(|a| self.node(a)) { let _ = self.tree().mov_after(node, prev); }
        // Never a retired slot (3, 9): those paint as slot 1.
        self.base_fields(&self.data(node), "audio", name, color.unwrap_or_else(|| crate::kept_color(count)));
        self.commit();
        node.to_string()
    }
    /// A return track after the last one; None when there are MAX_RETURNS.
    pub fn add_return(&mut self, name: &str) -> Option<String> {
        let song = self.song();
        let rets = &song.returns;
        if rets.len() >= MAX_RETURNS { return None; }
        let node = self.new_node();
        if let Some(last) = rets.last() { if let Some(p) = self.node(&last.id) { let _ = self.tree().mov_after(node, p); } }
        self.base_fields(&self.data(node), "return", name, crate::kept_color(8 + rets.len()));
        self.commit();
        Some(node.to_string())
    }
    pub fn add_midi_track(&mut self, name: &str, color: Option<i64>, after: Option<&str>) -> String {
        let id = self.add_track(name, color, after);
        if let Some(n) = self.node(&id) { self.data(n).insert("midi", true).unwrap(); }
        self.commit();
        id
    }
    /// A track's send to a return: dB (-60 or below is off) and pre-fader.
    pub fn set_send(&mut self, track: &str, ret: &str, db: f64, pre: bool) {
        let Some(n) = self.node(track) else { return };
        let v = if db <= -60.0 { SEND_OFF_DB } else { js_round(db * 10.0) / 10.0 };
        self.data(n).insert(&format!("send:{ret}"), llist(vec![lnum(v), LoroValue::Bool(pre)])).unwrap();
        self.commit();
    }
    /// Output: the track or return `id` plays into; None for Main (kept as such inside a group).
    pub fn set_audio_to(&mut self, id: &str, to: Option<&str>) {
        let Some(n) = self.node(id) else { return };
        let d = self.data(n);
        if getstr(&d, "kind").as_deref() != Some("audio") || to == Some(id) { return; }
        match to {
            None if self.parent_of(n).is_some() => d.insert("out", MAIN_OUT).unwrap(),
            None => d.insert("out", LoroValue::Null).unwrap(),
            Some(t) => d.insert("out", t).unwrap(),
        }
        self.commit();
    }
    /// Input: the track a take on `id` records from; None for none.
    pub fn set_audio_from(&mut self, id: &str, from: Option<&str>) {
        let Some(n) = self.node(id) else { return };
        let d = self.data(n);
        if getstr(&d, "kind").as_deref() != Some("audio") || from == Some(id) { return; }
        match from { None => d.insert("in", LoroValue::Null).unwrap(), Some(f) => d.insert("in", f).unwrap() }
        self.commit();
    }
    pub fn set_track(&mut self, id: &str, f: TrackFields) {
        let Some(n) = self.node(id) else { return };
        let d = self.data(n);
        if let Some(x) = f.name { d.insert("name", x).unwrap(); }
        if let Some(x) = f.volume_db { d.insert("volumeDb", lnum(x)).unwrap(); }
        if let Some(x) = f.pan { d.insert("pan", lnum(x)).unwrap(); }
        if let Some(x) = f.mute { d.insert("mute", x).unwrap(); }
        if let Some(x) = f.color { d.insert("color", LoroValue::I64(x)).unwrap(); }
        self.commit();
    }
    /// Make Inactive / Active.
    pub fn set_inactive(&mut self, ids: &[String], off: bool) {
        for id in ids {
            if let Some(n) = self.node(id) { let d = self.data(n); if off { d.insert("off", true).unwrap(); } else if d.get("off").is_some() { d.delete("off").unwrap(); } }
        }
        self.commit();
    }
    pub fn set_solo_safe(&mut self, ids: &[String], on: bool) {
        for id in ids {
            if let Some(n) = self.node(id) { let d = self.data(n); if on { d.insert("safe", true).unwrap(); } else if d.get("safe").is_some() { d.delete("safe").unwrap(); } }
        }
        self.commit();
    }
    /// Main's volume. A project with no Main node (masterId missing or its node gone) gets one, so the fader the
    /// person moved is never dropped while playback still plays the held value.
    pub fn set_master_volume(&mut self, db: f64) {
        let n = match self.main_node() { Some(n) => n, None => self.add_main() };
        self.data(n).insert("volumeDb", lnum(db)).unwrap();
        self.commit();
    }
    fn main_node(&self) -> Option<TreeID> {
        let id = getstr(&self.doc.get_map("meta"), "masterId")?;
        self.node(&id)
    }
    /// A Main node at the top of the tree, named by masterId (projects.rs genesis).
    fn add_main(&mut self) -> TreeID {
        let n = self.new_node();
        let _ = self.tree().mov_to(n, TreeParentId::Root, 0);
        let d = self.data(n);
        d.insert("kind", "master").unwrap();
        d.insert("name", "Master").unwrap(); // the code's name for Main
        self.doc.get_map("meta").insert("masterId", n.to_string()).unwrap();
        n
    }
    pub fn set_track_role(&mut self, id: &str, role: Option<&str>) {
        let Some(n) = self.node(id) else { return };
        let d = self.data(n);
        match role { Some(r) => d.insert("role", r).unwrap(), None => if d.get("role").is_some() { d.delete("role").unwrap() } }
        self.commit();
    }
    pub fn set_timebase(&mut self, ids: &[String], tb: &str) {
        for id in ids {
            if let Some(n) = self.node(id) { let d = self.data(n); if getstr(&d, "kind").as_deref() == Some("audio") { d.insert("tb", tb).unwrap(); } }
        }
        self.commit();
    }
    /// Soft delete (CD-24). The last track stays, as in Live (Leo 2026-12-07, "make one track always there"): false,
    /// and nothing changes, when `id` is it, or a group holding every track. Returns can always go.
    pub fn delete_track(&mut self, id: &str) -> bool {
        if self.node(id).is_none() || !self.leaves_a_track(&[id]) { return false; }
        self.drop_track(id)
    }
    /// `delete_track` without keeping the last one: for a step that puts tracks back itself (a template's tracks
    /// replacing the genesis ones).
    pub(crate) fn drop_track(&mut self, id: &str) -> bool {
        let Some(n) = self.node(id) else { return false };
        // A deleted VCA leaves its members at their own faders.
        for m in self.song().tracks.iter().filter(|t| t.vca_of.as_deref() == Some(id)) {
            if let Some(mn) = self.node(&m.id) { self.data(mn).insert("vcaOf", LoroValue::Null).unwrap(); }
        }
        let at = self.now();
        self.data(n).insert("deleted", lobj(vec![("by", LoroValue::from(self.user.as_str())), ("at", lnum(at))])).unwrap();
        self.commit();
        true
    }
    /// Whether a track (not a return) is left once `ids` and everything inside them go: one always stays.
    pub fn leaves_a_track(&self, ids: &[&str]) -> bool { self.song().leaves_a_track(ids) }

    // ---------- order and groups ----------

    /// Whether track `id` is `group` or inside it, at any depth.
    pub fn inside(&self, id: &str, group: &str) -> bool {
        let song = self.song();
        let mut x: Option<String> = Some(id.to_string());
        let mut k = 0;
        while let Some(cur) = x.clone() {
            if cur.is_empty() || k >= 16 { break; }
            if cur == group { return true; }
            x = find_track(&song, &cur).and_then(|t| t.parent.clone());
            k += 1;
        }
        false
    }
    fn level_of(&self, n: TreeID) -> usize { let mut d = 0; let mut p = self.parent_of(n); while let Some(q) = p { d += 1; if d >= 64 { break; } p = self.parent_of(q); } d }
    fn height_below(&self, n: TreeID) -> usize {
        let mut h = 0;
        for c in self.tree().children(TreeParentId::Node(n)).unwrap_or_default() {
            if !truthy(getv(&self.data(c), "deleted")) { h = h.max(1 + self.height_below(c)); }
        }
        h
    }
    pub fn move_track(&mut self, id: &str, before: Option<&str>) {
        let node = self.node(id);
        let song = self.song();
        let last = song.tracks.iter().filter(|t| t.parent.is_none()).last().map(|t| t.id.clone());
        let target = match before { Some(b) => self.node(b), None => last.filter(|l| l != id).and_then(|l| self.node(&l)) };
        let (Some(node), Some(target)) = (node, target) else { return };
        if before == Some(id) || self.inside(before.unwrap_or(""), id) { return; }
        if is_true(&self.data(node), "vca") && self.parent_of(target).is_some() { return; } // a VCA stays at the top
        // It lands at the target's level: groups nest at most MAX_DEPTH deep, as Move Into Group keeps them.
        if self.level_of(target) + self.height_below(node) > MAX_DEPTH { return; }
        let was = self.parent_of(node);
        let _ = if before.is_some() { self.tree().mov_before(node, target) } else { self.tree().mov_after(node, target) };
        let now = self.parent_of(node);
        self.settle_out(node, now.is_some() && now != was);
        self.commit();
    }
    /// Moves a track into a group, as its last member (`group` None: out to the top, after its group).
    pub fn move_into_group(&mut self, id: &str, group: Option<&str>) {
        let Some(node) = self.node(id) else { return };
        if Some(id) == group || group.is_some_and(|g| self.inside(g, id)) || (group.is_some() && is_true(&self.data(node), "vca")) { return; }
        match group {
            Some(g) => {
                let Some(gn) = self.node(g) else { return };
                if self.level_of(gn) + 1 + self.height_below(node) > MAX_DEPTH { return; }
                let n = self.tree().children(TreeParentId::Node(gn)).map_or(0, |c| c.len());
                let _ = self.tree().mov_to(node, TreeParentId::Node(gn), n);
                self.settle_out(node, true);
            }
            None => { let Some(p) = self.parent_of(node) else { return }; let _ = self.tree().mov_after(node, p); self.settle_out(node, false); }
        }
        self.commit();
    }
    /// Cmd+G: a group track where the first of them was, with them in it in track order. Returns its id.
    pub fn group_tracks(&mut self, ids: &[String], name: &str, closed: bool) -> Option<String> {
        let song = self.song();
        let order: Vec<&Track> = song.tracks.iter().filter(|t| t.kind == "audio" && !t.vca && ids.contains(&t.id)).collect();
        let picked: Vec<&Track> = order.iter().copied().filter(|t| !order.iter().any(|o| o.id != t.id && self.inside(&t.id, &o.id))).collect();
        if picked.is_empty() { return None; }
        let first = self.node(&picked[0].id)?;
        let parent = self.parent_of(first);
        let at = self.level_of(first);
        if picked.iter().any(|t| at + 1 + self.height_below(self.node(&t.id).unwrap()) > MAX_DEPTH) { return None; }
        let idx = self.index_of(first);
        let g = self.tree().create_at(parent.map_or(TreeParentId::Root, TreeParentId::Node), idx).ok()?;
        let d = self.data(g);
        d.insert("id", g.to_string()).unwrap();
        d.insert("kind", "audio").unwrap();
        d.insert("group", true).unwrap();
        d.insert("name", name).unwrap();
        d.insert("color", LoroValue::I64(picked[0].color)).unwrap();
        d.insert("volumeDb", LoroValue::I64(0)).unwrap();
        d.insert("pan", LoroValue::I64(0)).unwrap();
        d.insert("mute", false).unwrap();
        if closed { d.insert("closed", true).unwrap(); }
        for (i, t) in picked.iter().enumerate() {
            let n = self.node(&t.id).unwrap();
            let _ = self.tree().mov_to(n, TreeParentId::Node(g), i);
            self.settle_out(n, true);
        }
        self.commit();
        Some(g.to_string())
    }
    /// A VCA following the picked tracks, after the last one at the top level. Returns its id.
    pub fn add_vca(&mut self, ids: &[String], name: &str) -> Option<String> {
        let song = self.song();
        let picked: Vec<&Track> = song.tracks.iter().filter(|t| ids.contains(&t.id) && !t.vca && t.kind == "audio").collect();
        let last = picked.last()?;
        let mut top = self.node(&last.id)?;
        let mut k = 0;
        while let Some(p) = self.parent_of(top) { if k >= 16 { break; } top = p; k += 1; }
        let idx = self.index_of(top) + 1;
        let v = self.tree().create_at(TreeParentId::Root, idx).ok()?;
        let d = self.data(v);
        d.insert("id", v.to_string()).unwrap();
        d.insert("kind", "audio").unwrap();
        d.insert("vca", true).unwrap();
        d.insert("name", name).unwrap();
        d.insert("color", LoroValue::I64(picked[0].color)).unwrap();
        d.insert("volumeDb", LoroValue::I64(0)).unwrap();
        d.insert("pan", LoroValue::I64(0)).unwrap();
        d.insert("mute", false).unwrap();
        for t in &picked { if let Some(n) = self.node(&t.id) { self.data(n).insert("vcaOf", v.to_string()).unwrap(); } }
        self.commit();
        Some(v.to_string())
    }
    /// Track `id` follows VCA `vca` (None: none).
    pub fn set_vca(&mut self, id: &str, vca: Option<&str>) {
        let Some(n) = self.node(id) else { return };
        let song = self.song();
        if vca.is_some_and(|v| !find_track(&song, v).is_some_and(|t| t.vca)) || is_true(&self.data(n), "vca") { return; }
        match vca { Some(v) => self.data(n).insert("vcaOf", v).unwrap(), None => self.data(n).insert("vcaOf", LoroValue::Null).unwrap() }
        self.commit();
    }
    /// A moved track's Output › Main (`out` = MAIN_OUT, Main past its groups) after the move: a track that joined a
    /// group sums into it, and one at the top plays to Main plainly, so the mark never outlives the group it skipped.
    fn settle_out(&self, n: TreeID, joined: bool) {
        let d = self.data(n);
        if getstr(&d, "out").as_deref() == Some(MAIN_OUT) && (joined || self.parent_of(n).is_none()) { d.insert("out", LoroValue::Null).unwrap(); }
    }
    pub fn ungroup(&mut self, id: &str) {
        let Some(g) = self.node(id) else { return };
        if !is_true(&self.data(g), "group") { return; }
        let mut after = g;
        for n in self.tree().children(TreeParentId::Node(g)).unwrap_or_default() {
            let _ = self.tree().mov_after(n, after);
            let nd = self.data(n);
            if getstr(&nd, "out").as_deref() == Some(id) { nd.insert("out", LoroValue::Null).unwrap(); }
            self.settle_out(n, false);
            after = n;
        }
        let at = self.now();
        self.data(g).insert("deleted", lobj(vec![("by", LoroValue::from(self.user.as_str())), ("at", lnum(at))])).unwrap();
        self.commit();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_old_files_protect_track_mark_is_ignored() {
        let doc = loro::LoroDoc::new();
        doc.set_peer_id(1).unwrap();
        doc.get_map("meta").insert("bpm", 120).unwrap();
        doc.commit();
        let mut e = Editor::new(doc, None, "u1", Env::fixed(1_700_000_000_000.0));
        let t = e.add_track("Bass", None, None);
        let mk = e.add_marker(4.0 * PPQ, "Verse");
        // What Protect Track wrote before 2026-12-03: nobody else edits a project, so nothing reads it now.
        let mark = lobj(vec![("by", LoroValue::from("u2")), ("name", LoroValue::from("Anna")), ("at", lnum(1.0))]);
        e.data(e.node(&t).unwrap()).insert("protect", mark.clone()).unwrap();
        e.doc.get_map("meta").insert("tempoProtect", mark).unwrap();
        e.commit();
        e.set_track(&t, TrackFields { volume_db: Some(-30.0), ..Default::default() });
        e.insert_time(0.0, 4.0 * PPQ);
        let s = e.song();
        let bass = s.tracks.iter().find(|x| x.id == t).unwrap();
        assert_eq!(bass.volume_db, -30.0, "the fader moves");
        assert_eq!(s.markers.iter().find(|m| m.id == mk).map(|m| m.tick), Some(8.0 * PPQ), "a song-wide time edit goes ahead");
        assert!(!bass.extra.contains_key("protect") && !s.meta_extra.contains_key("tempoProtect"), "the old keys are left out");
    }
}

impl Song {
    /// Whether a track (not a return) is left once `ids` and everything inside them go: a project keeps one, as in
    /// Live (Leo 2026-12-07). Returns, or ids already gone, leave the tracks as they are.
    pub fn leaves_a_track(&self, ids: &[&str]) -> bool {
        if !self.tracks.iter().any(|t| ids.contains(&t.id.as_str())) { return true; }
        let inside = |t: &str| {
            let mut x = Some(t.to_string());
            for _ in 0..16 {
                let Some(cur) = x else { break };
                if ids.contains(&cur.as_str()) { return true; }
                x = find_track(self, &cur).and_then(|t| t.parent.clone());
            }
            false
        };
        self.tracks.iter().any(|t| !inside(&t.id))
    }
}
