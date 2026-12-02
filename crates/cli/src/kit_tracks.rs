//! arrange/kitTracks.ts, the part that draws nothing and prints nothing: track families, the tidy plan (one-shots
//! for a kit, the rest into closed groups by family) and making the groups. Printing a kit needs togeda-render and
//! isn't here.
use crate::midi::{fpt, notes_in};
use crate::project::Open;
use togeda_project::types::{Clip, Note, Song, Track};
use togeda_project::PPQ;
use serde_json::Value;

/// model.ts playedIn: the notes heard in [a, b), note ops applied (repeats, first/later, recurrence).
pub fn played_in(c: &Clip, a: f64, b: f64) -> Vec<Note> {
    let mut out = vec![];
    for (n, pass) in notes_in(c, a, b) {
        let op = n.op.as_ref();
        let oc = op.and_then(|o| o.get("oc")).and_then(Value::as_str);
        if oc == Some("first") && pass > 0 { continue; }
        if oc == Some("later") && pass == 0 { continue; }
        if let Some(rec) = op.and_then(|o| o.get("rec")).and_then(Value::as_array) {
            let (k, bits) = (rec.first().and_then(Value::as_i64).unwrap_or(1).max(1), rec.get(1).and_then(Value::as_i64).unwrap_or(0));
            if (bits >> (pass as i64 % k)) & 1 == 0 { continue; }
        }
        let rp = op.and_then(|o| o.get("rp")).and_then(Value::as_f64).unwrap_or(0.0);
        if rp < 2.0 { out.push(n); continue; }
        let k = rp as i64;
        let e = 2f64.powf(-op.and_then(|o| o.get("rc")).and_then(Value::as_f64).unwrap_or(0.0));
        let at = |i: i64| n.t + crate::util::js_round(n.d * (i as f64 / k as f64).powf(e));
        for i in 0..k {
            let (t, d) = (at(i), (at(i + 1) - at(i)).max(1.0));
            if t < b && t + d > a { out.push(Note { id: format!("{}~{i}", n.id), t, d, ..n.clone() }); }
        }
    }
    out
}
/// kitTracks.ts trackHits: a track's notes in song ticks as the engine plays them: (tick, end).
pub fn track_hits(s: &Song, id: &str) -> Vec<TrackHit> {
    let f = fpt(s);
    let mut out = vec![];
    for c in s.clips.iter().filter(|c| c.span.t == id && c.lane.is_none() && c.notes.is_some() && !c.mute) {
        let (o, b) = (c.span.o / f, c.span.o / f + c.span.n / f);
        for n in played_in(c, o, b) { if n.off { continue; } out.push(TrackHit { tick: c.span.s + n.t.max(o) - o, end: c.span.s + (n.t + n.d).min(b) - o, p: n.p, v: n.v }); }
    }
    out.sort_by(|a, b| a.tick.partial_cmp(&b.tick).unwrap().then(a.p.cmp(&b.p)));
    out
}
/// A source track's note as heard: song ticks, pitch and velocity.
#[derive(Clone, Debug)]
pub struct TrackHit { pub tick: f64, pub end: f64, pub p: i64, pub v: i64 }
pub fn instrument_of(t: &Track) -> bool {
    let Some(s) = t.fx.first() else { return false };
    t.midi && s.inst && !(t.off || s.bypass || s.rack.as_ref().is_some_and(|r| t.racks.iter().any(|x| &x.id == r && x.bypass)))
}
/// kitTracks.ts oneShotProblem: whether a track can be a kit's source (None when it can).
fn one_shot_problem(s: &Song, t: &Track) -> Option<String> {
    if !t.midi || t.group || t.vca || t.off { return Some(format!("{} isn't a MIDI track that plays", t.name)); }
    if !instrument_of(t) && t.fx.iter().any(|s| !s.bypass) { return Some(format!("{} has no instrument first", t.name)); }
    if t.fx.iter().skip(1).any(|s| !s.bypass) { return Some(format!("{} has plug-ins after its instrument (a kit has none per pad)", t.name)); }
    let role = t.role.clone().or_else(|| crate::ops_mix::guess_role(&t.name).map(str::to_string));
    if let Some(r) = role.filter(|r| r == "bass" || r == "chords" || r == "pad") { return Some(format!("{} is a {r} part", t.name)); }
    let hits = track_hits(s, &t.id);
    if hits.is_empty() { return Some(format!("{} has no notes", t.name)); }
    if hits.iter().any(|h| h.end - h.tick > 2.0 * PPQ) { return Some(format!("{} holds notes longer than 2 beats", t.name)); }
    let span = (hits[hits.len() - 1].tick - hits[0].tick) / PPQ;
    if hits.len() > 1 && hits.len() as f64 / span.max(1.0) > 2.0 { return Some(format!("{} plays more than 2 hits a beat", t.name)); }
    None
}

/// kitTracks.ts familyOf: "Whoosh A" → (whoosh, Whooshes), "UI Tap" → (ui, UI); one word has none.
pub fn family_of(name: &str) -> Option<(String, String)> {
    let n = name.split_whitespace().collect::<Vec<_>>().join(" ");
    if let Some((base, last)) = n.rsplit_once(' ') {
        let lettered = (last.len() == 1 && last.chars().all(|c| c.is_ascii_uppercase())) || (!last.is_empty() && last.len() <= 3 && last.chars().all(|c| c.is_ascii_digit()));
        if lettered && !base.is_empty() {
            let l = base.to_lowercase();
            let plural = if ["s", "sh", "ch", "x", "z"].iter().any(|e| l.ends_with(e)) { format!("{base}es") }
                else if l.ends_with('y') && l.len() >= 2 && !"aeiou".contains(l.as_bytes()[l.len() - 2] as char) { format!("{}ies", &base[..base.len() - 1]) }
                else { format!("{base}s") };
            return Some((l, plural));
        }
    }
    let words: Vec<&str> = n.split(' ').collect();
    if words.len() < 2 || words[0].chars().count() < 2 { return None; }
    Some((words[0].to_lowercase(), words[0].to_string()))
}

pub struct TidyPlan { pub groups: Vec<(String, Vec<String>)>, pub kit: Option<(String, Vec<String>)>, pub kept: Vec<String> }
/// kitTracks.ts tidyPlan.
pub fn tidy_plan(s: &Song, kit: bool) -> TidyPlan {
    let loose: Vec<&Track> = s.tracks.iter().filter(|t| t.kind == "audio" && !t.group && !t.vca && !t.off && t.parent.is_none()).collect();
    let shots: Vec<&Track> = if kit { loose.iter().copied().filter(|t| one_shot_problem(s, t).is_none()).collect() } else { vec![] };
    let kit_ids: Vec<String> = if shots.len() >= 3 { shots.iter().map(|t| t.id.clone()).collect() } else { vec![] };
    let kit = (!kit_ids.is_empty()).then(|| (kit_name(&shots), kit_ids.clone()));
    let mut fams: Vec<(String, String, Vec<String>)> = vec![];
    for t in &loose {
        if kit_ids.contains(&t.id) { continue; }
        let Some((key, name)) = family_of(&t.name) else { continue };
        match fams.iter_mut().find(|f| f.0 == key) { Some(f) => f.2.push(t.id.clone()), None => fams.push((key, name, vec![t.id.clone()])) }
    }
    let groups: Vec<(String, Vec<String>)> = fams.into_iter().filter(|f| f.2.len() >= 2).map(|f| (f.1, f.2)).collect();
    let used: Vec<&String> = kit_ids.iter().chain(groups.iter().flat_map(|g| g.1.iter())).collect();
    TidyPlan { kept: loose.iter().filter(|t| !used.contains(&&t.id)).map(|t| t.id.clone()).collect(), groups, kit }
}
fn kit_name(ts: &[&Track]) -> String {
    let mut n: Vec<(String, String, usize)> = vec![];
    for t in ts { if let Some((k, name)) = family_of(&t.name) { match n.iter_mut().find(|x| x.0 == k) { Some(x) => x.2 += 1, None => n.push((k, name, 1)) } } }
    let mut top: Option<&(String, String, usize)> = None;
    for x in &n { if top.is_none_or(|t| x.2 > t.2) { top = Some(x); } }
    match top { Some(t) if t.2 * 2 >= ts.len() => format!("{} Kit", t.1), _ => "One-Shots".into() }
}

/// kitTracks.ts makeGroups: each into a group track of its name (one there already is used), closed.
pub fn make_groups(o: &mut Open, groups: &[(String, Vec<String>)]) -> Vec<String> {
    let mut out = vec![];
    for (name, ids) in groups {
        let sg = o.ed.song();
        let ids: Vec<String> = ids.iter().filter(|id| sg.tracks.iter().any(|t| &t.id == *id)).cloned().collect();
        if ids.is_empty() { continue; }
        let have = sg.tracks.iter().find(|t| t.group && t.name.to_lowercase() == name.to_lowercase()).map(|t| t.id.clone());
        drop(sg);
        let names = |o: &Open| { let sg = o.ed.song(); ids.iter().map(|id| sg.tracks.iter().find(|t| &t.id == id).map_or("undefined".to_string(), |t| t.name.clone())).collect::<Vec<_>>().join(", ") };
        match have {
            Some(g) => { for id in &ids { if !o.ed.inside(id, &g) { o.ed.move_into_group(id, Some(&g)); } } }
            None => if o.ed.group_tracks(&ids, name, true).is_none() { out.push(format!("{name}: couldn't group {}", names(o))); continue; },
        }
        out.push(format!("{name} (group): {}", names(o)));
    }
    out
}
