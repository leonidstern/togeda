//! The project's history (Loro changes): `history`, and `diff`'s "the project as it was before" forks.
use crate::util::*;
use anyhow::{anyhow, bail, Result};
use loro::{Frontiers, LoroDoc, VersionVector, ID};

#[derive(Debug, Clone)]
pub struct Ch { pub peer: u64, pub counter: i32, pub len: i32, pub ts: i64, pub lamport: u32, pub msg: Option<String> }

/// Every change in the doc (what `doc.getAllChanges()` lists), read from the change store by id: no op is exported.
/// In Lamport order, as the JSON export lists them (a tie, two people editing at once, goes by peer id).
pub fn all_changes(doc: &LoroDoc) -> Vec<Ch> {
    doc.commit();
    let mut ends: Vec<(u64, i32)> = doc.oplog_vv().iter().map(|(p, c)| (*p, *c)).collect();
    ends.sort_unstable();
    let mut out = vec![];
    for (peer, end) in ends {
        let mut counter = 0i32;
        while counter < end {
            let Some(m) = doc.get_change(ID::new(peer, counter)) else { break };
            let (start, len) = (m.id.counter, (m.len as i32).max(1));
            out.push(Ch { peer, counter: start, len, ts: m.timestamp, lamport: m.lamport, msg: m.message.as_deref().map(str::to_string) });
            counter = start + len;
        }
    }
    out.sort_by_key(|c| (c.lamport, c.peer));
    out
}

/// The former implementation (JSON export), kept to check `all_changes` against.
#[cfg(test)]
fn all_changes_json(doc: &LoroDoc) -> Vec<Ch> {
    doc.commit();
    let Ok(schema) = doc.export_json_updates_without_peer_compression(&VersionVector::default(), &doc.oplog_vv()) else { return vec![] };
    let Ok(v) = serde_json::to_value(&schema) else { return vec![] };
    let mut out = vec![];
    for c in v["changes"].as_array().into_iter().flatten() {
        let Some((counter, peer)) = c["id"].as_str().and_then(|s| s.split_once('@')) else { continue };
        let counter: i32 = counter.parse().unwrap_or(0);
        let (peer, len) = (peer.parse().unwrap_or(0u64), doc.get_change(ID::new(peer.parse().unwrap_or(0u64), counter)).map_or(1, |m| m.len as i32));
        out.push(Ch { peer, counter, len, ts: c["timestamp"].as_i64().unwrap_or(0), lamport: c["lamport"].as_u64().unwrap_or(0) as u32, msg: c["msg"].as_str().map(str::to_string) });
    }
    out
}
fn fork_at_vv(doc: &LoroDoc, vv: &VersionVector) -> Result<LoroDoc> {
    let f = doc.vv_to_frontiers(vv);
    doc.fork_at(&f).map_err(|e| anyhow!("fork: {e}"))
}

/// The project as it was just before `since` (an ISO time or "10m" ago) or before the last `runs` named runs.
pub fn before(doc: &LoroDoc, since: Option<&str>, runs: Option<f64>) -> Result<LoroDoc> {
    let all = all_changes(doc);
    let mut cut = f64::INFINITY;
    let mut cut_lamport = u32::MAX;
    if let Some(s) = since {
        let t = s.trim();
        let rel = t.char_indices().last().and_then(|(i, u)| {
            let k = match u { 's' => 1.0, 'm' => 60.0, 'h' => 3600.0, _ => return None };
            let n = t[..i].trim().parse::<f64>().ok().filter(|_| t[..i].trim().bytes().all(|b| b.is_ascii_digit() || b == b'.'))?;
            Some(n * k)
        });
        cut = match rel { Some(d) => now_ms() / 1000.0 - d, None => parse_iso(s).map_or(f64::NAN, |x| x / 1000.0) };
        if !cut.is_finite() { bail!("--since: a time (2026-11-28T08:00) or an age (10m, 2h), not \"{s}\""); }
    } else {
        let mut named: Vec<&Ch> = all.iter().filter(|c| c.msg.as_deref().is_some_and(|m| !m.is_empty())).collect();
        named.sort_by(|x, y| y.ts.cmp(&x.ts).then(y.lamport.cmp(&x.lamport)));
        let mut msgs: Vec<&str> = vec![];
        for c in &named { let m = c.msg.as_deref().unwrap(); if !msgs.contains(&m) { msgs.push(m); } }
        let n = runs.unwrap_or(1.0).max(1.0) as usize;
        if msgs.is_empty() { bail!("no named runs in this project yet: use --since"); }
        let pick: Vec<&str> = msgs.into_iter().take(n).collect();
        cut_lamport = all.iter().filter(|c| c.msg.as_deref().is_some_and(|m| pick.contains(&m))).map(|c| c.lamport).min().unwrap_or(u32::MAX);
    }
    // Every change before the cut (by time, or by Lamport time for runs; a change with no time counts as before).
    let early = |c: &Ch| if cut_lamport < u32::MAX { c.lamport < cut_lamport } else { c.ts == 0 || (c.ts as f64) < cut };
    let mut vv = VersionVector::default();
    let mut have: std::collections::HashMap<u64, i32> = Default::default();
    for c in all.iter().filter(|c| early(c)) { let e = have.entry(c.peer).or_insert(0); *e = (*e).max(c.counter + c.len); }
    for (p, k) in have { vv.insert(p, k); }
    fork_at_vv(doc, &vv)
}

/// The project as the person heard it when they wrote comment `id` (its `heard` frontier).
pub fn heard_open(doc: &LoroDoc, comments: Option<&LoroDoc>, id: &str) -> Result<LoroDoc> {
    let threads = comments.map(togeda_project::comments::read_comments).unwrap_or_default();
    let t = threads.iter().find(|t| t.id == id).ok_or_else(|| anyhow!("no comment \"{id}\" (togeda comments lists them)"))?;
    let heard: Vec<(u64, i32)> = t.heard.as_ref().and_then(|h| h.as_array()).map(|a| a.iter().filter_map(|x| Some((x["peer"].as_str()?.parse().ok().or_else(|| x["peer"].as_u64())?, x["counter"].as_i64()? as i32))).collect()).unwrap_or_default();
    if heard.is_empty() { bail!("comment {id} doesn't say what was heard (written before it was kept, or by an agent): use --since"); }
    let vv = doc.oplog_vv();
    if heard.iter().any(|(p, c)| vv.get(p).copied().unwrap_or(0) <= *c) {
        bail!("comment {id} was written on a version this folder doesn't have yet: save in the window first");
    }
    let f: Frontiers = heard.iter().map(|(p, c)| ID::new(*p, *c)).collect();
    doc.fork_at(&f).map_err(|e| anyhow!("fork: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    type K = (u64, i32, i32, i64, u32, Option<String>);
    fn key(c: &Ch) -> K { (c.peer, c.counter, c.len, c.ts, c.lamport, c.msg.clone()) }

    #[test]
    fn all_changes_matches_json_export() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../fixtures");
        let mut files: Vec<std::path::PathBuf> = std::fs::read_dir(dir.join("parity")).expect("crates/fixtures/parity").flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "togeda")).collect();
        files.sort();
        assert!(!files.is_empty(), "no parity fixtures found");
        if dir.join("big.togeda").exists() { files.push(dir.join("big.togeda")); }
        for (n, f) in files.iter().enumerate() {
            let parts = togeda_project::file::read_parts(f).unwrap();
            let doc = LoroDoc::new();
            doc.import(&parts.song).unwrap();
            if n == 0 {
                // commits with a message, with none, and with an empty one
                for (i, m) in ["Test: one", "", "Test: two"].iter().enumerate() {
                    doc.get_map("zz").insert(&format!("k{i}"), i as i64).unwrap();
                    if !m.is_empty() { doc.set_next_commit_message(m); }
                    doc.commit();
                }
                doc.get_map("zz").insert("k9", 9i64).unwrap();
                doc.set_next_commit_message("");
                doc.commit();
            }
            if n == 0 {
                // two more peers editing in turns, so their Lamport times interleave
                let (p1, p2) = (doc.fork(), doc.fork());
                p1.set_peer_id(7).unwrap();
                p2.set_peer_id(3).unwrap();
                for i in 0..6i64 {
                    let (w, r) = if i % 2 == 0 { (&p1, &p2) } else { (&p2, &p1) };
                    w.get_map("zz").insert(&format!("p{i}"), i).unwrap();
                    w.commit();
                    r.import(&w.export(loro::ExportMode::updates(&r.oplog_vv())).unwrap()).unwrap();
                }
                doc.import(&p1.export(loro::ExportMode::updates(&doc.oplog_vv())).unwrap()).unwrap();
                doc.import(&p2.export(loro::ExportMode::updates(&doc.oplog_vv())).unwrap()).unwrap();
            }
            let (mut a, mut b) = (all_changes(&doc), all_changes_json(&doc));
            // the same order too (Lamport; the export leaves a tie's order open, here it goes by peer)
            assert!(b.windows(2).all(|w| w[0].lamport <= w[1].lamport), "export order {}", f.display());
            b.sort_by_key(|c| (c.lamport, c.peer));
            assert_eq!(a.iter().map(key).collect::<Vec<_>>(), b.iter().map(key).collect::<Vec<_>>(), "order {}", f.display());
            a.sort_by_key(|c| (c.peer, c.counter));
            b.sort_by_key(|c| (c.peer, c.counter));
            assert!(!a.is_empty());
            assert_eq!(a.iter().map(key).collect::<Vec<_>>(), b.iter().map(key).collect::<Vec<_>>(), "{}", f.display());
        }
    }
}
