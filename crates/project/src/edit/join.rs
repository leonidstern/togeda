//! Consolidate on a MIDI track (Live's Cmd+J on MIDI clips, #839): the MIDI clips a span of time covers become one
//! MIDI clip over that span. Every note plays where it played (a clip trimmed at an edge gives only what sounded), a
//! looping clip's repeats are written out, its controller lanes come along, and gaps between clips are empty bars
//! in the new clip. The clip takes the first clip's name and color, as in Live. The caller makes it one Undo step.
use super::notes2::NoteEdit;
use super::*;
use serde_json::Value;
use std::collections::BTreeMap;

/// A lane's value at a source tick: straight lines between points, flat before the first and after the last (the
/// snapshot's `cc_at`).
fn cc_at(pts: &[(f64, f64)], t: f64) -> f64 {
    let Some(first) = pts.first() else { return 0.0 };
    if t <= first.0 { return first.1; }
    for w in pts.windows(2) {
        let ((t0, v0), (t1, v1)) = (w[0], w[1]);
        if t < t1 { return if t1 > t0 { v0 + (v1 - v0) * (t - t0) / (t1 - t0) } else { v1 }; }
    }
    pts[pts.len() - 1].1
}

/// Whether a note plays in loop pass `pass` (its first/later and recurrence operators, as `played_in` reads them),
/// and its operators without those two once the loop is written out.
fn pass_op(op: Option<&Value>, pass: usize) -> Option<Option<Value>> {
    let Some(Value::Object(o)) = op else { return Some(op.cloned()) };
    match o.get("oc").and_then(Value::as_str) {
        Some("first") if pass > 0 => return None,
        Some("later") if pass == 0 => return None,
        _ => {}
    }
    if let Some(rec) = o.get("rec").and_then(Value::as_array) {
        let int = |v: Option<&Value>| v.and_then(Value::as_f64).map(|x| x as i64);
        let (k, bits) = (int(rec.first()).unwrap_or(1).max(1), int(rec.get(1)).unwrap_or(0));
        if (bits >> (pass as i64 % k)) & 1 == 0 { return None; }
    }
    let mut left = o.clone();
    left.remove("oc");
    left.remove("rec");
    Some((!left.is_empty()).then_some(Value::Object(left)))
}

/// The source windows a clip plays for its source ticks [a, b): (from, to, shift back to the written-out tick), its
/// loop's passes each their own window (as the snapshot's `cc_events` reads them).
fn windows(ml: Option<(f64, f64)>, a: f64, b: f64) -> Vec<(f64, f64, f64)> {
    let Some((ls, ll)) = ml.filter(|m| m.1 > 0.0) else { return vec![(a, b, 0.0)] };
    let mut out = vec![];
    if a < ls { out.push((a, b.min(ls), 0.0)); }
    let mut k = ((a - ls) / ll).floor().max(0.0);
    while ls + k * ll < b && out.len() < 65_536 {
        let (w0, w1, off) = (a.max(ls + k * ll), b.min(ls + (k + 1.0) * ll), k * ll);
        if w1 > w0 { out.push((w0 - off, w1 - off, off)); }
        k += 1.0;
    }
    out
}

impl Editor {
    /// The MIDI clips on `track` between ticks `s` and `e` (muted ones and take lanes left out) joined into one new
    /// MIDI clip from `s` to `e`; what was there goes. Run it inside `tx` for one Undo step. Returns the new clip, None when there was no MIDI clip.
    pub fn join_midi(&mut self, track: &str, s: f64, e: f64) -> Option<String> {
        let song = self.song();
        let t = find_track(&song, track)?;
        if !t.midi || !holds_clips(Some(t)) || !(e > s) { return None; }
        let fpt = (60.0 / 120.0 / PPQ) * song.rate;
        let mut inside: Vec<&Clip> = song.clips.iter().map(|c| &**c)
            .filter(|c| c.span.t == track && c.lane.is_none() && !c.mute && c.notes.is_some() && c.span.s < e && c.end_tick > s).collect();
        if inside.is_empty() { return None; }
        inside.sort_by(|a, b| a.span.s.total_cmp(&b.span.s));
        let first = inside[0];
        let name: String = [first.name.as_str(), t.name.as_str(), "MIDI"].into_iter().find(|n| !n.is_empty()).unwrap_or("MIDI").to_string();
        let color = first.color;
        let mut notes: Vec<NoteEdit> = vec![];
        let mut cc: BTreeMap<String, Vec<(f64, f64)>> = BTreeMap::new();
        for c in &inside {
            let o = c.span.o / fpt;
            let (a, b) = (c.span.s.max(s), c.end_tick.min(e));
            if b <= a { continue; }
            // Source ticks played, and where a source tick lands in the new clip.
            let (sa, sb) = (o + a - c.span.s, o + b - c.span.s);
            let at = |src: f64| c.span.s + src - o - s;
            for (n, pass) in notes_in_pass(c.notes.as_deref().unwrap_or(&[]), c.ml, sa, sb) {
                let op = if c.ml.is_some() { match pass_op(n.op.as_ref(), pass) { Some(op) => op, None => continue } } else { n.op.clone() };
                // A note across the clip's edge sounds only inside it.
                let (t0, t1) = (n.t.max(sa), (n.t + n.d).min(sb));
                if t1 <= t0 { continue; }
                notes.push(NoteEdit { id: None, p: n.p as f64, t: at(t0), d: t1 - t0, v: n.v as f64, lk: Some(n.lk), c: Some(n.c), r: Some(n.r), off: Some(n.off), op: Some(op) });
            }
            for (lane, pts) in c.cc.iter().flatten() {
                if pts.is_empty() { continue; }
                let out = cc.entry(lane.clone()).or_default();
                for (w0, w1, off) in windows(c.ml, sa, sb) {
                    let (n0, n1) = (at(w0 + off), at(w1 + off));
                    // Across a gap the lane held the last clip's value until this clip sent its own.
                    if let Some(&(_, held)) = out.last() { out.push((n0, held)); }
                    out.push((n0, cc_at(pts, w0)));
                    out.extend(pts.iter().filter(|p| p.0 > w0 && p.0 < w1).map(|p| (at(p.0 + off), p.1)));
                    out.push((n1, cc_at(pts, w1)));
                }
            }
        }
        drop(song);
        // Committed as it goes (the notes are written into a clip the song already lists): the caller's one Undo step
        // (`Editor::tx`) holds them all.
        self.clear_range_with(&[track.to_string()], s, e, true);
        let id = self.add_midi_clip(track, s, e - s, Some(&name), &[], None, true)?;
        if !notes.is_empty() { self.edit_notes_full(&id, &notes, &[], false, false); }
        for (lane, pts) in &cc {
            let mut p = pts.clone();
            p.dedup();
            self.set_clip_cc(&id, lane, Some(&p), false);
        }
        if color.is_some() { self.set_clip_look(&[id.clone()], None, Some(color), None); }
        Some(id)
    }
}
