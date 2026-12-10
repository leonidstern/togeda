//! Tracks from another project (model.ts `copyTracksFrom`): Import Tracks, Bring Back Tracks and Save as New Project
//! all copy tracks out of a second song into this one, each as a new track with its clips (take lanes too, or only the
//! pieces inside a range), plug-ins with their settings, racks, sends, automation, volume, pan, mute and color.
//! Where a track plays: Output to a copied track follows the copy, to a track this project has (a duplicate, a
//! version) stays; a send goes to the return with the same id here (a version of this project), else the one with the
//! same name, else a new return copied from the source while there is room (MAX_RETURNS); a group comes along with
//! `groups`. Anything else plays to Main. Input works the same way. Plug-in lanes and devices' modulation follow the
//! copied slots. Duplicate Track copies the Session View slots too (the scenes are this project's).
//! Not here: other Session View slots and clips (`copy_scenes_from`), comments, and drum kits' sample files.
use super::*;
use crate::tempo::TempoMap;
use std::collections::HashMap;

/// Which tracks, and where their time goes.
#[derive(Clone, Debug, Default)]
pub struct CopyOpts {
    /// The source's audio tracks to copy (groups, VCAs and returns are left out), any order: they land in the source's.
    pub ids: Vec<String>,
    /// Ticks added to every clip and point after the tempo mapping (At the Insert Line).
    pub shift: f64,
    /// Only the source's ticks [s, e): clips cut to fit (take lanes left out), automation points inside.
    pub range: Option<(f64, f64)>,
    /// Added to a name this project already has, e.g. " (Mix v3)" or Duplicate Track's [`DUPLICATE`]; a name still
    /// taken then gets " 2", " 3" and on ("Bass copy 2"). Without a suffix the name gets " 2".
    pub suffix: String,
    /// The new tracks go right after this one, else at the end.
    pub after: Option<String>,
    /// The groups they are in come too, holding them (Save as New Project); otherwise they land at the top.
    pub groups: bool,
    /// A template: the source's whole order stays (groups beside their members), and VCAs come with their members.
    pub in_order: bool,
}

/// Duplicate Track's suffix, as the Mac's Finder names a copy (Leo 2026-12-03): "Bass copy", then "Bass copy 2"; a copy
/// of "Bass copy 2" is "Bass copy 3", not "Bass copy 2 copy".
pub const DUPLICATE: &str = " copy";

/// "Bass copy 2" as "Bass" when copies are named with `suffix` " copy": the name the next copy counts from.
/// A Duplicate's root and the copy number it already has ("Bass copy 2" is ("Bass", 2), "Bass copy" ("Bass", 1),
/// "Bass" ("Bass", 0)); other suffixes keep the name whole.
fn copy_root<'a>(name: &'a str, suffix: &str) -> (&'a str, usize) {
    if suffix != DUPLICATE { return (name, 0); }
    let (base, n) = match name.rsplit_once(' ') {
        Some((b, n)) if !n.is_empty() && n.len() <= 9 && n.bytes().all(|c| c.is_ascii_digit()) => (b, n.parse().unwrap_or(1)),
        _ => (name, 1),
    };
    match base.strip_suffix(DUPLICATE).filter(|r| !r.is_empty()) { Some(r) => (r, n), None => (name, 0) }
}

/// What came in: the new audio tracks (in order), the sends that had no return to go to, and which new track and
/// clip each source one became (for comments).
#[derive(Clone, Debug, Default)]
pub struct Copied {
    pub tracks: Vec<String>,
    pub lost_sends: usize,
    pub track_map: HashMap<String, String>,
    pub clip_map: HashMap<String, String>,
}

fn num_of(v: &LoroValue) -> Option<f64> { match v { LoroValue::I64(i) => Some(*i as f64), LoroValue::Double(d) => Some(*d), _ => None } }

impl Editor {
    fn copy_node(&mut self) -> TreeID {
        let n = self.tree().create(TreeParentId::Root).expect("create a node");
        self.data(n).insert("id", n.to_string()).unwrap();
        n
    }
    fn fresh_id(&mut self, map: &mut HashMap<String, String>, old: &str) -> String {
        if let Some(n) = map.get(old) { return n.clone(); }
        let n = self.new_id();
        map.insert(old.to_string(), n.clone());
        n
    }

    /// The node's own keys (not its clips and points) with fresh plug-in, rack and lane ids. `at` maps a tick of the
    /// source to one here (a take copy's bounds move with the clips).
    fn copy_node_keys(&mut self, to: &LoroMap, from: &LoroMap, fresh: &mut HashMap<String, String>, ranged: bool, at: &dyn Fn(f64) -> f64) {
        for k in from.keys() {
            let k = k.to_string();
            if matches!(k.as_str(), "id" | "name" | "deleted" | "protect" | "out" | "in" | "mix" | "vcaOf") || k.starts_with("send:") { continue; }
            let Some(v) = from.get(&k) else { continue };
            if let Some(slot) = k.strip_prefix("fx:") {
                let ValueOrContainer::Container(Container::Map(m)) = v else { continue };
                if truthy(getv(&m, "deleted")) { continue; }
                let nk = self.fresh_id(fresh, slot);
                let nm = to.insert_container(&format!("fx:{nk}"), LoroMap::new()).unwrap();
                for fk in m.keys() {
                    let fk = fk.to_string();
                    let Some(ValueOrContainer::Value(val)) = m.get(&fk) else { continue };
                    let val = match (&fk[..], &val) {
                        ("rack", LoroValue::String(r)) => LoroValue::from(self.fresh_id(fresh, r).as_str()),
                        _ => val,
                    };
                    // A device's modulation moves the copied slot's knob.
                    let fk = super::fx::mod_key_with(&fk, |sl| Some(self.fresh_id(fresh, sl))).unwrap_or(fk);
                    nm.insert(&fk, val).unwrap();
                }
            } else if let Some(rid) = k.strip_prefix("rack:") {
                let ValueOrContainer::Container(Container::Map(m)) = v else { continue };
                let nk = self.fresh_id(fresh, rid);
                let nm = to.insert_container(&format!("rack:{nk}"), LoroMap::new()).unwrap();
                for fk in m.keys() {
                    let fk = fk.to_string();
                    let Some(ValueOrContainer::Value(val)) = m.get(&fk) else { continue };
                    // A macro's map: `map:<macro>:<slot>:<param>`, its slot id made fresh.
                    let key = if fk.starts_with("map:") {
                        let a = fk[4..].find(':').map(|i| i + 4);
                        let b = a.and_then(|a| fk[a + 1..].find(':').map(|i| i + a + 1));
                        match (a, b) {
                            (Some(a), Some(b)) if a > 4 && b > a => format!("{}{}{}", &fk[..=a], self.fresh_id(fresh, &fk[a + 1..b]), &fk[b..]),
                            _ => continue,
                        }
                    } else { fk };
                    nm.insert(&key, val).unwrap();
                }
            } else if let Some(lane) = k.strip_prefix("lane:") {
                if let ValueOrContainer::Value(val) = v { let nk = self.fresh_id(fresh, lane); to.insert(&format!("lane:{nk}"), val).unwrap(); }
            } else if k.starts_with("comp:") {
                if let ValueOrContainer::Value(val) = v {
                    // "" plays no take there: it stays "".
                    let val = match &val { LoroValue::String(s) if !s.is_empty() => LoroValue::from(self.fresh_id(fresh, s).as_str()), _ => val };
                    to.insert(&k, val).unwrap();
                }
            } else if k.starts_with("cmp:") {
                if let (ValueOrContainer::Value(LoroValue::Map(c)), false) = (v, ranged) {
                    let (s, e) = (c.get("s").and_then(num_of), c.get("e").and_then(num_of));
                    let (Some(s), Some(e), Some(LoroValue::String(lane))) = (s, e, c.get("lane")) else { continue };
                    let lane = if lane.is_empty() { String::new() } else { self.fresh_id(fresh, lane) };
                    let id = self.new_id();
                    let a = c.get("at").cloned().unwrap_or(LoroValue::I64(0));
                    to.insert(&format!("cmp:{id}"), lobj(vec![("s", lnum(at(s))), ("e", lnum(at(e))), ("lane", LoroValue::from(lane.as_str())), ("at", a)])).unwrap();
                }
            } else if let ValueOrContainer::Value(val) = v {
                // A plug-in lane (`auto:fx:<slot>:<param>`) follows the copied slot.
                let k = k.strip_prefix("auto:").and_then(|t| super::fx::fx_target_with(t, |sl| Some(self.fresh_id(fresh, sl)))).map_or(k, |t| format!("auto:{t}"));
                to.insert(&k, val).unwrap();
            }
        }
    }

    /// Duplicate Track: each of `ids` copied right after itself ("Bass copy"), with its clips, plug-ins and routing.
    /// Reads from a fork of the doc as it is now, so the copies never read each other; the fork is given the song
    /// already read instead of reading the whole project again (Leo 2026-12-04, "do recs" on the 120 fps page, 3:
    /// that read was most of Duplicate Track's time in a big project). Returns the copies' ids.
    pub fn duplicate_tracks(&mut self, ids: &[String]) -> Vec<String> {
        let now = self.song();
        let scratch = Editor::new(self.doc.fork(), None, "duplicate", Env::real());
        *scratch.cache.borrow_mut() = Some(now);
        let mut out = vec![];
        for t in ids {
            let c = self.copy_tracks_from(&scratch, &CopyOpts { ids: vec![t.clone()], after: Some(t.clone()), suffix: DUPLICATE.into(), ..Default::default() });
            out.extend(c.tracks);
        }
        out
    }

    /// Copies tracks of `src` into this project (see the module's words). Writes without committing a step of its own
    /// beyond one commit: the caller wraps it in `tx` so it is one Undo step.
    pub fn copy_tracks_from(&mut self, src: &Editor, o: &CopyOpts) -> Copied {
        let (here, there) = (self.song(), src.song());
        let (sm, dm): (&TempoMap, &TempoMap) = (map_of(&there), map_of(&here));
        let same_map = super::time::map_text(sm) == super::time::map_text(dm);
        let (range, shift) = (o.range, o.shift);
        // Bars tracks keep their bar, Time tracks their time when the two tempo maps differ.
        let at = |tick: f64, tb: &str| (if same_map || tb != "time" { tick } else { dm.tick_at(sm.frame_at(tick)) }).round().max(0.0) + shift;
        let by_id: HashMap<&str, &Track> = there.tracks.iter().map(|t| (t.id.as_str(), t)).collect();
        let mut fresh: HashMap<String, String> = HashMap::new();
        let mut names: std::collections::HashSet<String> = here.tracks.iter().map(|t| t.name.clone()).collect();
        let mut name_of = |name: &str| {
            if !names.contains(name) { names.insert(name.to_string()); return name.to_string(); }
            // The whole suffix and a number always fit in 64 characters: the root gives way.
            let (root, from) = copy_root(name, &o.suffix);
            // Numbering goes on from the copy's own number: a copy of "Bass copy 2" is "Bass copy 3" or later.
            // The number is never cut, so every candidate differs and the search ends.
            let label = |i: usize| {
                let num = if i == 1 { String::new() } else { format!(" {i}") };
                let room = 64usize.saturating_sub(num.chars().count());
                let keep = room.saturating_sub(o.suffix.chars().count()).max(8);
                let body: String = root.chars().take(keep).chain(o.suffix.chars()).take(room).collect();
                body + &num
            };
            let mut i = from + 1;
            while names.contains(&label(i)) { i += 1; }
            let n = label(i);
            names.insert(n.clone());
            n
        };

        // Returns: this project's by id (a version of it), by name, else a copy while there is room.
        let mut return_for: HashMap<String, Option<String>> = HashMap::new();
        let mut room = MAX_RETURNS.saturating_sub(here.returns.len());
        let mut last_return: Option<TreeID> = here.returns.last().and_then(|r| self.node(&r.id));

        let wanted: Vec<&Track> = there.tracks.iter().filter(|t| o.ids.contains(&t.id) && (holds_clips(Some(t)) || (o.in_order && t.vca))).collect();
        let mut group_ids: Vec<String> = vec![];
        if o.groups {
            for t in &wanted {
                let mut chain: Vec<String> = vec![];
                let mut p = t.parent.clone();
                while let Some(g) = p { chain.insert(0, g.clone()); p = by_id.get(g.as_str()).and_then(|x| x.parent.clone()); }
                for g in chain { if !group_ids.contains(&g) { group_ids.push(g); } }
            }
        }
        let mut copied: HashMap<String, String> = HashMap::new();
        let mut made: Vec<(&Track, TreeID)> = vec![];
        let mut prev: Option<TreeID> = o.after.as_deref().and_then(|a| self.node(a));
        let order: Vec<&str> = if o.in_order {
            there.tracks.iter().filter(|t| group_ids.contains(&t.id) || wanted.iter().any(|w| w.id == t.id)).map(|t| t.id.as_str()).collect()
        } else { group_ids.iter().map(String::as_str).chain(wanted.iter().map(|t| t.id.as_str())).collect() };
        for sid in order {
            let (Some(t), Some(from_node)) = (by_id.get(sid).copied(), src.node(sid)) else { continue };
            let node = self.copy_node();
            let (d, from) = (self.data(node), src.data(from_node));
            let tb = t.timebase.clone();
            self.copy_node_keys(&d, &from, &mut fresh, range.is_some(), &|x| at(x, &tb));
            d.insert("name", name_of(&t.name).as_str()).unwrap();
            let pnode = t.parent.as_ref().and_then(|p| copied.get(p)).and_then(|p| self.node(p));
            if let Some(p) = pnode {
                let len = self.tree().children(TreeParentId::Node(p)).map_or(0, |c| c.len());
                let _ = self.tree().mov_to(node, TreeParentId::Node(p), len);
            } else {
                if let Some(pv) = prev { let _ = self.tree().mov_after(node, pv); }
                prev = Some(node);
            }
            copied.insert(sid.to_string(), node.to_string());
            made.push((t, node));
        }

        // Where each plays, now that every copy has its id.
        let mut lost_sends = 0;
        for (t, node) in &made {
            let (d, from) = (self.data(*node), src.data(src.node(&t.id).expect("a copied node exists")));
            for k in from.keys() {
                let k = k.to_string();
                let Some(rid) = k.strip_prefix("send:") else { continue };
                let Some(ValueOrContainer::Value(v)) = from.get(&k) else { continue };
                match self.return_for(src, &there, &here, rid, &mut return_for, &mut room, &mut last_return, &mut fresh, &at) {
                    Some(to) => d.insert(&format!("send:{to}"), v).unwrap(),
                    None => lost_sends += 1,
                }
            }
            let out = match t.out.as_deref() {
                None | Some("") => None,
                Some(o) if o == MAIN_OUT => Some(MAIN_OUT.to_string()),
                Some(o) => match copied.get(o) {
                    Some(c) => Some(c.clone()),
                    None if there.returns.iter().any(|r| r.id == o) => self.return_for(src, &there, &here, o, &mut return_for, &mut room, &mut last_return, &mut fresh, &at),
                    None if here.tracks.iter().any(|x| x.id == o && !x.vca) => Some(o.to_string()),
                    None => None,
                },
            };
            if let Some(out) = out { d.insert("out", out.as_str()).unwrap(); }
            let input = match t.input.as_deref() {
                Some(i) if copied.contains_key(i) => Some(copied[i].clone()),
                Some(i) if i == "mic" || i.starts_with("hw:") || here.tracks.iter().chain(&here.returns).any(|x| x.id == i && !x.vca) => Some(i.to_string()),
                _ => None,
            };
            if let Some(i) = input { d.insert("in", i.as_str()).unwrap(); }
            // A mix group or VCA this project has (a version of it) is kept.
            if let Some(m) = t.mix.as_deref().filter(|m| here.mix_groups.iter().any(|g| g.id == *m)) { d.insert("mix", m).unwrap(); }
            if let Some(v) = t.vca_of.as_deref().filter(|v| here.tracks.iter().any(|x| x.id == *v && x.vca)) { d.insert("vcaOf", v).unwrap(); }
            else if let Some(v) = t.vca_of.as_deref().and_then(|v| copied.get(v)).filter(|_| o.in_order) { d.insert("vcaOf", v.as_str()).unwrap(); }
        }

        // Clips, in their order (a later one plays over an earlier one).
        let cut: Option<HashMap<String, Clip>> = range.map(|(s, e)| {
            let ids: Vec<String> = wanted.iter().map(|t| t.id.clone()).collect();
            src.range_pieces(&ids, s, e).into_iter().map(|c| (c.id.clone(), c)).collect()
        });
        let clips = self.doc.get_map("clips");
        let mut clip_map = HashMap::new();
        for c in there.clips.iter() {
            let Some(nt) = copied.get(&c.span.t) else { continue };
            let piece = match &cut { Some(m) => match m.get(&c.id) { Some(p) => Some(p), None => continue }, None => None };
            let Some(from) = src.clip(&c.id) else { continue };
            let tb = by_id.get(c.span.t.as_str()).map_or("bars", |t| t.timebase.as_str());
            let nid = self.new_id();
            let m = clips.insert_container(&nid, LoroMap::new()).unwrap();
            let span = &piece.unwrap_or(c).span;
            for k in from.keys() {
                let k = k.to_string();
                if matches!(k.as_str(), "tf" | "lg" | "alias") { continue; }
                let Some(ValueOrContainer::Value(v)) = from.get(&k) else { continue };
                let v = match k.as_str() {
                    "span" => span_value(&Span { t: nt.clone(), s: at(span.s, tb), ..span.clone() }),
                    "ct" => lnum(self.next_ct()),
                    "lane" => match &v { LoroValue::String(l) if !l.is_empty() => LoroValue::from(self.fresh_id(&mut fresh, l).as_str()), _ => v },
                    _ => v,
                };
                m.insert(&k, v).unwrap();
            }
            if let Some(p) = piece {
                match &p.fades { Some(f) => m.insert("fades", lv(f)).unwrap(), None => { let _ = m.delete("fades"); } }
                match p.xf { Some(x) => m.insert("xf", lnum(x)).unwrap(), None => { let _ = m.delete("xf"); } }
            }
            clip_map.insert(c.id.clone(), nid);
        }

        // Automation.
        for (t, node) in &made {
            let to = node.to_string();
            self.copy_points(&there, &t.id, &to, &t.timebase, range, &mut fresh, &at);
        }

        // The files list: the audio comes with its names.
        let used: std::collections::HashSet<&str> = there.clips.iter().filter(|c| copied.contains_key(&c.span.t)).filter_map(|c| c.blob.as_deref()).collect();
        let files = self.doc.get_map("files");
        for f in there.files.iter().filter(|f| !f.deleted && used.contains(f.hash.as_str())) {
            if here.files.iter().any(|x| x.hash == f.hash && !x.deleted) { continue; }
            let at_now = self.now();
            let mut p = vec![("name", LoroValue::from(f.name.as_str())), ("frames", lnum(f.frames)), ("folder", LoroValue::Null),
                ("by", LoroValue::from(self.user.as_str())), ("at", lnum(at_now))];
            if let Some(s) = f.stamp { p.push(("stamp", lnum(s))); }
            files.insert(&f.hash, lobj(p)).unwrap();
        }
        self.commit();
        // Duplicate Track: the copy's Session View slots in the same scenes (Live); after the commit, as they read the copy.
        if o.suffix == DUPLICATE {
            for c in there.session.clips.iter().filter(|c| here.session.scenes.iter().any(|s| s.id == c.scene)) {
                if let Some(nt) = copied.get(&c.track) { self.copy_slot(c, nt, &c.scene); }
            }
            self.commit();
        }
        let tracks = made.iter().map(|(t, n)| (t, n)).filter(|(t, _)| holds_clips(Some(t))).map(|(_, n)| n.to_string()).collect();
        Copied { tracks, lost_sends, track_map: copied, clip_map }
    }

    /// This new project as a template of `src` (File › Save as Template…, New from Template, `togeda new --from`): its
    /// tempo, signature, every return, track and group with plug-ins and their settings, racks, sends, routing and
    /// faders, Main's level and plug-ins; no clips or audio unless `audio` (tracks' automation: its value at the start), its sections
    /// when `sections`. The genesis tracks go first. Plug-in settings are the caller's to copy (the file's parts).
    pub fn make_template_from(&mut self, src: &Editor, audio: bool, sections: bool) {
        let sg = src.song();
        self.set_tempo(sg.bpm, 0.0);
        if (sg.sig.0, sg.sig.1) != (4, 4) { self.set_sig(sg.sig.0 as u32, sg.sig.1 as u32); }
        let mine: Vec<String> = self.song().tracks.iter().map(|t| t.id.clone()).collect();
        for id in mine { self.drop_track(&id); } // the source's tracks come next
        self.commit();
        // Every return in the source's order, also those no track sends to.
        let here = self.song();
        let mut memo: HashMap<String, Option<String>> = HashMap::new();
        let mut room = MAX_RETURNS.saturating_sub(here.returns.len());
        let mut last: Option<TreeID> = here.returns.last().and_then(|r| self.node(&r.id));
        let mut fresh: HashMap<String, String> = HashMap::new();
        for r in &sg.returns {
            self.return_for(src, &sg, &here, &r.id, &mut memo, &mut room, &mut last, &mut fresh, &|x, _| x);
        }
        self.commit();
        let ids: Vec<String> = sg.tracks.iter().map(|t| t.id.clone()).collect();
        let range = if audio { None } else { Some((0.0, 0.0)) };
        self.copy_tracks_from(src, &CopyOpts { ids, range, groups: true, in_order: true, ..Default::default() });
        self.copy_main_from(src, &|x| x);
        if let Some(m) = &sg.main { self.set_master_volume(m.volume_db); }
        if !audio {
            // Clips' files listed by the copy: none came.
            let files: Vec<String> = self.song().files.iter().filter(|f| !f.deleted).map(|f| f.hash.clone()).collect();
            if !files.is_empty() { self.delete_files(&files); }
        }
        if sections { for k in &sg.markers { self.add_marker(k.tick, &k.name); } }
        self.commit();
    }

    /// The return here that source return `rid`'s sends go to: the same id, else the same name, else a new copy.
    #[allow(clippy::too_many_arguments)]
    fn return_for(&mut self, src: &Editor, there: &Song, here: &Song, rid: &str, memo: &mut HashMap<String, Option<String>>, room: &mut usize,
        last: &mut Option<TreeID>, fresh: &mut HashMap<String, String>, at: &dyn Fn(f64, &str) -> f64) -> Option<String> {
        if let Some(m) = memo.get(rid) { return m.clone(); }
        let r = there.returns.iter().find(|x| x.id == rid)?;
        let mut to = here.returns.iter().find(|x| x.id == rid).or_else(|| here.returns.iter().find(|x| x.name == r.name)).map(|x| x.id.clone());
        if let (None, true, Some(from_node)) = (&to, *room > 0, src.node(rid)) {
            *room -= 1;
            let node = self.copy_node();
            let (d, from) = (self.data(node), src.data(from_node));
            self.copy_node_keys(&d, &from, fresh, false, &|x| at(x, "bars"));
            d.insert("name", r.name.as_str()).unwrap();
            if let Some(l) = *last { let _ = self.tree().mov_after(node, l); }
            *last = Some(node);
            to = Some(node.to_string());
            self.copy_points(there, rid, &node.to_string(), "bars", None, fresh, at);
        }
        memo.insert(rid.to_string(), to.clone());
        to
    }

    /// A source node's automation points on `to`: inside `range` with the lane's value at both ends so it plays the same.
    /// A plug-in lane's slot is its copy's (`fresh`).
    #[allow(clippy::too_many_arguments)]
    fn copy_points(&mut self, there: &Song, from: &str, to: &str, tb: &str, range: Option<(f64, f64)>, fresh: &mut HashMap<String, String>, at: &dyn Fn(f64, &str) -> f64) {
        let pts_map = self.doc.get_map("autoPts");
        for l in there.auto_lanes.iter().filter(|l| l.node == from && !l.pts.is_empty()) {
            let mut pts: Vec<(f64, f64, f64)> = l.pts.iter().map(|p| (p.tick, p.v, p.sub as f64)).collect();
            if let Some((s, e)) = range {
                let inside: Vec<_> = pts.iter().copied().filter(|p| p.0 > s && p.0 < e).collect();
                pts = std::iter::once((s, super::template::auto_value_at(&l.pts, &l.target, s), 0.0)).chain(inside).chain(std::iter::once((e, super::template::auto_value_at(&l.pts, &l.target, e), 0.0))).collect();
            }
            let target = super::fx::fx_target_with(&l.target, |sl| Some(self.fresh_id(fresh, sl))).unwrap_or_else(|| l.target.clone());
            let r = format!("{to}/{target}");
            for (tick, v, sub) in pts {
                let id = self.new_id();
                pts_map.insert(&id, llist(vec![LoroValue::from(r.as_str()), lnum(at(tick, tb)), lnum(v), lnum(sub)])).unwrap();
            }
        }
    }

    /// Main of `src` into this project's Main (a DAWproject joining an open project; web model.ts importProject's
    /// `master`): its volume when it has one, its plug-ins and racks after this Main's own (fresh ids), and its
    /// automation lanes, each point's tick through `at`. How many plug-ins and lanes came; (0, 0) when either has no Main.
    pub fn copy_main_from(&mut self, src: &Editor, at: &dyn Fn(f64) -> f64) -> (usize, usize) {
        let (here, there) = (self.song(), src.song());
        let (Some(hm), Some(sm)) = (here.main.as_ref(), there.main.as_ref()) else { return (0, 0) };
        let (Some(hn), Some(sn)) = (self.node(&hm.id), src.node(&sm.id)) else { return (0, 0) };
        let (to, from) = (self.data(hn), src.data(sn));
        let base = hm.fx.iter().map(|s| s.pos).fold(-1.0, f64::max) + 1.0;
        let mut fresh: HashMap<String, String> = HashMap::new();
        for k in from.keys() {
            let k = k.to_string();
            let Some(v) = from.get(&k) else { continue };
            if k == "volumeDb" {
                if let ValueOrContainer::Value(val) = v { if num_of(&val).is_some_and(|d| d != 0.0) { to.insert("volumeDb", val).unwrap(); } }
            } else if let Some(slot) = k.strip_prefix("fx:") {
                let ValueOrContainer::Container(Container::Map(m)) = v else { continue };
                if truthy(getv(&m, "deleted")) { continue; }
                let nk = self.fresh_id(&mut fresh, slot);
                let nm = to.insert_container(&format!("fx:{nk}"), LoroMap::new()).unwrap();
                for fk in m.keys() {
                    let fk = fk.to_string();
                    let Some(ValueOrContainer::Value(val)) = m.get(&fk) else { continue };
                    let val = match (&fk[..], &val) {
                        ("rack", LoroValue::String(r)) => LoroValue::from(self.fresh_id(&mut fresh, r).as_str()),
                        ("pos", p) => lnum(base + num_of(p).unwrap_or(0.0)),
                        _ => val,
                    };
                    nm.insert(&fk, val).unwrap();
                }
            } else if let Some(rid) = k.strip_prefix("rack:") {
                let ValueOrContainer::Container(Container::Map(m)) = v else { continue };
                let nk = self.fresh_id(&mut fresh, rid);
                let nm = to.insert_container(&format!("rack:{nk}"), LoroMap::new()).unwrap();
                for fk in m.keys() {
                    let fk = fk.to_string();
                    let Some(ValueOrContainer::Value(val)) = m.get(&fk) else { continue };
                    nm.insert(&fk, val).unwrap();
                }
            } else if let Some(lane) = k.strip_prefix("lane:") {
                if let ValueOrContainer::Value(val) = v { let nk = self.fresh_id(&mut fresh, lane); to.insert(&format!("lane:{nk}"), val).unwrap(); }
            }
        }
        let fx = sm.fx.len();
        // A plug-in's lane names its slot ("fx:<slot>:<param>"): the slot's new key.
        let pts_map = self.doc.get_map("autoPts");
        let mut lanes = 0;
        for l in there.auto_lanes.iter().filter(|l| l.node == sm.id && !l.pts.is_empty()) {
            let target = match super::fx::fx_target_with(&l.target, |slot| fresh.get(slot).cloned()) {
                Some(t) => t,
                None if l.target.starts_with("fx:") => continue,
                None => l.target.clone(),
            };
            lanes += 1;
            let r = format!("{}/{target}", hm.id);
            for p in &l.pts {
                let id = self.new_id();
                pts_map.insert(&id, llist(vec![LoroValue::from(r.as_str()), lnum(at(p.tick).round().max(0.0)), lnum(p.v), lnum(p.sub as f64)])).unwrap();
            }
        }
        self.commit();
        (fx, lanes)
    }

    /// The Session View of `src` for the tracks copied from it (`track_map`, source id to new id): a new scene after
    /// this project's own for each source scene with a clip on one of them, each clip in its slot, and their files in
    /// Project Audio. (scenes, clips) made.
    pub fn copy_scenes_from(&mut self, src: &Editor, track_map: &HashMap<String, String>) -> (usize, usize) {
        let there = src.song();
        let mut scene_ids: HashMap<String, String> = HashMap::new();
        let mut clips = 0;
        for sc in &there.session.scenes {
            for c in there.session.clips.iter().filter(|c| c.scene == sc.id) {
                let Some(t) = track_map.get(&c.track) else { continue };
                let scene = match scene_ids.get(&sc.id) { Some(s) => s.clone(), None => { let s = self.add_scene(&sc.name, None, false); scene_ids.insert(sc.id.clone(), s.clone()); s } };
                if self.copy_slot(c, t, &scene).is_none() { continue; }
                clips += 1;
                if let Some(f) = c.blob.as_ref().and_then(|b| there.files.iter().find(|f| &f.hash == b && !f.deleted)) {
                    if !self.song().files.iter().any(|x| x.hash == f.hash && !x.deleted) { self.add_file(&f.hash, &f.name, f.frames, None, false); }
                }
            }
        }
        self.commit();
        (scene_ids.len(), clips)
    }
}
