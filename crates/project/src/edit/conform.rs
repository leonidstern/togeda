//! Conform (web arrange/conform.ts applyConform): after a new cut of the picture, every clip, automation point,
//! section and time comment moves with the picture it was on. Taken-out picture takes its audio with it, new picture
//! gets silence, moved shots take theirs along. The caller wraps it in one undo step (`tx`).
use super::*;
use crate::tempo::PPQ;

/// A stretch of the new cut, frames [n0, n0 + len), showing old frames [o0, o0 + len).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Run { pub n0: i64, pub o0: i64, pub len: i64, pub moved: bool }
/// What the comparison of two cuts found (frames count from each picture's first).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Comparison {
    pub runs: Vec<Run>,
    /// New frames no old frame looks like: new picture, as (n0, len).
    pub added: Vec<(i64, i64)>,
    /// Old frames the new cut doesn't show, as (o0, len).
    pub removed: Vec<(i64, i64)>,
    pub old_frames: i64,
    pub new_frames: i64,
}

impl Comparison {
    /// No changes: one run showing every old frame where it was.
    pub fn unchanged(&self) -> bool {
        self.runs.len() == 1 && self.runs[0].n0 == 0 && self.runs[0].o0 == 0 && self.added.is_empty() && self.removed.is_empty()
    }
}

/// A fingerprint's cells: 16 x 9.
pub const PRINT: usize = 16 * 9;
const COARSE: usize = 6; // 3 x 2 regions
/// Two frames are the same picture (re-encoded, regraded) below CLOSE; up to SAME only when nothing nearer fits.
const CLOSE: f64 = 4.5;
const SAME: f64 = 12.0;

/// Fingerprints by frame index (from the picture's first frame), any order, gaps allowed.
pub type Prints = [(i64, [f32; PRINT])];

struct Frames { n: i64, norm: Vec<u8>, mean: Vec<u8>, coarse: Vec<u8>, has: Vec<u8>, motion: Vec<f32> }

fn frames(p: &Prints) -> Frames {
    let n = p.iter().map(|(f, _)| f + 1).max().unwrap_or(0).clamp(0, 60 * 60 * 24 * 61);
    let nu = n as usize;
    let (mut norm, mut mean, mut coarse, mut has) = (vec![0u8; nu * PRINT], vec![0u8; nu], vec![0u8; nu * COARSE], vec![0u8; nu]);
    for (f, src) in p {
        if *f < 0 || *f >= n { continue; }
        let f = *f as usize;
        let src: Vec<f64> = src.iter().map(|v| v.round().clamp(0.0, 255.0) as f64).collect();
        let m = src.iter().sum::<f64>() / PRINT as f64;
        let vr: f64 = src.iter().map(|v| (v - m).powi(2)).sum();
        // Not stretched past a sixteenth of the range: in a flat frame grain and compression would read as picture.
        let sd = (vr / PRINT as f64).sqrt().max(16.0);
        let o = f * PRINT;
        for k in 0..PRINT { norm[o + k] = (128.0 + ((src[k] - m) / sd) * 40.0).round().clamp(0.0, 255.0) as u8; }
        mean[f] = m.round() as u8;
        has[f] = 1;
        // 3 x 2 regions of the evened-out picture, for a quick first look.
        for r in 0..COARSE {
            let (rx, ry) = (r % 3, r / 3);
            let (mut s, mut c) = (0u32, 0u32);
            for y in ry * 4..9.min(ry * 4 + 5) { for x in (rx * 16) / 3..((rx + 1) * 16) / 3 { s += norm[o + y * 16 + x] as u32; c += 1; } }
            coarse[f * COARSE + r] = (s as f64 / c as f64).round() as u8;
        }
    }
    // A frame the reader skipped borrows the one before, so a gap never reads as a change.
    for f in 1..nu {
        if has[f] == 0 && has[f - 1] != 0 {
            norm.copy_within((f - 1) * PRINT..f * PRINT, f * PRINT);
            coarse.copy_within((f - 1) * COARSE..f * COARSE, f * COARSE);
            mean[f] = mean[f - 1];
            has[f] = 2;
        }
    }
    let mut fr = Frames { n, norm, mean, coarse, has, motion: vec![0.0; nu] };
    // How much each frame differs from the closer of its neighbours.
    for f in 0..n {
        let a = if f > 0 { dist(&fr, f, &fr, f - 1) } else { 255.0 };
        let b = if f + 1 < n { dist(&fr, f, &fr, f + 1) } else { 255.0 };
        fr.motion[f as usize] = a.min(b) as f32;
    }
    fr
}

fn dist(a: &Frames, i: i64, b: &Frames, j: i64) -> f64 {
    if i < 0 || j < 0 || i >= a.n || j >= b.n || a.has[i as usize] == 0 || b.has[j as usize] == 0 { return 255.0; }
    let (oa, ob) = (i as usize * PRINT, j as usize * PRINT);
    let d: i64 = (0..PRINT).map(|k| (a.norm[oa + k] as i64 - b.norm[ob + k] as i64).abs()).sum();
    d as f64 / PRINT as f64 + 0.15 * (a.mean[i as usize] as f64 - b.mean[j as usize] as f64).abs()
}

/// New frame i shows old frame j: they look the same, or alike and closer than the old frames either side (a heavily
/// compressed copy of a slow shot).
fn same(a: &Frames, i: i64, b: &Frames, j: i64) -> bool {
    let d = dist(a, i, b, j);
    if d < CLOSE { return true; }
    if d >= SAME { return false; }
    d < a.motion[i as usize] as f64 * 0.5 || d <= dist(a, i, b, j - 1).min(dist(a, i, b, j + 1)) + 0.25
}

/// How far new frames [from, to) around `mid` agree with old frames `delta` on: the matched stretch, and how alike it
/// is. One frame that differs ends it (a flash is a change).
fn walk(a: &Frames, b: &Frames, mid: i64, delta: i64, from: i64, to: i64) -> (i64, i64, f64) {
    let (mut s, mut e) = (mid, mid + 1);
    while s > from && same(a, s - 1, b, s - 1 + delta) { s -= 1; }
    while e < to && same(a, e, b, e + delta) { e += 1; }
    // How alike they are on the way, at up to 24 frames: the closer of two shifts that match as far is the right one.
    let (mut d, mut k) = (0.0, 0.0);
    let step = ((e - s) / 24).max(1);
    let mut j = s;
    while j < e { d += dist(a, j, b, j + delta); k += 1.0; j += step; }
    (s, e, d / k)
}

/// Nothing matched around `mid`: it is new picture (one frame each side too in a long stretch), and the rest is looked
/// at again, so one new frame (a flash) in a short stretch doesn't make the frames around it new. New stretches side by
/// side are joined at the end.
fn split_added(added: &mut Vec<(i64, i64)>, todo: &mut Vec<(i64, i64)>, f0: i64, f1: i64, m: i64) {
    let (a, b) = if f1 - f0 > 8 { ((m - 1).max(f0), (m + 2).min(f1)) } else { (m, m + 1) };
    added.push((a, b - a));
    if a > f0 { todo.push((f0, a)); }
    if b < f1 { todo.push((b, f1)); }
}

/// How many stretches a comparison looks at before it gives up (two cuts with nothing in common).
const BUDGET: usize = 20000;

/// Compares the cut the audio follows (`old`) with a new one. `new_cuts` (cut marks of the new cut, seconds of its
/// picture) only decide where to start looking. Err when the cuts differ in too many places to finish: a comparison
/// that left frames unchecked must not decide what Conform takes out.
pub fn compare_cuts(old: &Prints, new: &Prints, fps: f64, new_cuts: &[f64]) -> Result<Comparison, String> {
    let (a, b) = (frames(new), frames(old));
    struct R { n0: i64, o0: i64, len: i64 }
    let mut runs: Vec<R> = vec![];
    let mut added: Vec<(i64, i64)> = vec![];
    // Ranges of the new cut still to place, leftmost first.
    let mut bounds = vec![0];
    bounds.extend(new_cuts.iter().map(|t| (t * fps).round() as i64).filter(|f| *f > 0 && *f < a.n));
    bounds.push(a.n);
    let mut todo: Vec<(i64, i64)> = bounds.windows(2).filter(|w| w[1] > w[0]).map(|w| (w[0], w[1])).collect();
    let delta_near = |runs: &[R], at: i64| -> i64 {
        let mut best: Option<(i64, i64)> = None; // (delta, gap)
        for r in runs {
            let gap = if at < r.n0 { r.n0 - at } else if at >= r.n0 + r.len { at - (r.n0 + r.len) + 1 } else { 0 };
            if best.is_none_or(|b| gap < b.1) { best = Some((r.o0 - r.n0, gap)); }
        }
        best.map_or(0, |b| b.0)
    };
    let mut guard = 0;
    while !todo.is_empty() {
        guard += 1;
        if guard > BUDGET { return Err("the cuts differ in too many places to compare them frame by frame".into()); }
        todo.sort_by_key(|t| t.0);
        let (from, to) = todo.remove(0);
        let mid = (from + to) / 2;
        if a.has[mid as usize] == 0 { added.push((from, to - from)); continue; }
        // Old frames that look like the middle one: a quick look by region, then the whole fingerprint.
        let mut cands: Vec<(i64, f64)> = vec![];
        let ca = mid as usize * COARSE;
        for j in 0..b.n {
            if b.has[j as usize] == 0 { continue; }
            let ok = (0..COARSE).all(|r| (a.coarse[ca + r] as i32 - b.coarse[j as usize * COARSE + r] as i32).abs() < 14);
            if ok && same(&a, mid, &b, j) { cands.push((j, dist(&a, mid, &b, j))); }
        }
        if cands.is_empty() { split_added(&mut added, &mut todo, from, to, mid); continue; }
        cands.sort_by(|x, y| x.1.total_cmp(&y.1));
        let near = delta_near(&runs, mid);
        // The longest match wins; a still or black frame matches anywhere, so the neighbours' shift wins when it matches about as far.
        let mut tried: Vec<(i64, f64)> = cands.iter().take(300).copied().collect();
        if let Some(k) = cands.iter().find(|c| c.0 - mid == near) { if !tried.iter().any(|t| t.0 == k.0) { tried.push(*k); } }
        struct Got { delta: i64, s: i64, e: i64, d: f64 }
        let walks: Vec<Got> = tried.iter().map(|c| { let delta = c.0 - mid; let (s, e, d) = walk(&a, &b, mid, delta, from, to); Got { delta, s, e, d } }).collect();
        let longest = walks.iter().map(|w| w.e - w.s).max().unwrap_or(0) as f64;
        // Of the shifts that match about as far as the longest, the closest match; the neighbours' shift when it is as close.
        let far: Vec<&Got> = walks.iter().filter(|w| (w.e - w.s) as f64 >= longest * 0.9).collect();
        let closest = far.iter().map(|w| w.d).fold(f64::INFINITY, f64::min);
        let kept = far.iter().find(|w| w.delta == near && w.d <= closest + 0.5).copied();
        let pick = kept.unwrap_or_else(|| far.iter().copied().reduce(|x, y| if y.d < x.d - 1e-9 || ((y.d - x.d).abs() <= 1e-9 && (y.delta - near).abs() < (x.delta - near).abs()) { y } else { x }).unwrap());
        let len = pick.e - pick.s;
        if len < 3.min(to - from) { split_added(&mut added, &mut todo, from, to, mid); continue; }
        runs.push(R { n0: pick.s, o0: pick.s + pick.delta, len });
        if pick.s > from { todo.push((from, pick.s)); }
        if pick.e < to { todo.push((pick.e, to)); }
    }
    runs.sort_by_key(|r| r.n0);
    // Within a shot the shift can't change: runs a frame or two apart with shifts a frame or two apart (a compressed
    // copy of a slow shot) are one run at the longest one's shift; the few frames between them aren't new picture.
    struct M { n0: i64, o0: i64, len: i64, best: i64 }
    let mut merged: Vec<M> = vec![];
    for r in &runs {
        let d = r.o0 - r.n0;
        let join = merged.last().is_some_and(|last| {
            if r.n0 - (last.n0 + last.len) > 4 || (d - (last.o0 - last.n0)).abs() > 2 { return false; }
            // The frames between must still look like the old ones at the shift that wins: a flash between two matches is a change.
            let use_d = if r.len > last.best { d } else { last.o0 - last.n0 };
            // The joined run must still show frames of the old cut, from its first to its last.
            let (o0, end) = (last.n0 + use_d, r.n0 + r.len + use_d);
            if o0 < 0 || end > b.n { return false; }
            // Every frame that would show another old frame, not only the gap: the run whose shift loses moves to the
            // winner's. The joined run so far was checked at its own shift already.
            let from = if use_d == last.o0 - last.n0 { last.n0 + last.len } else { last.n0 };
            (from..r.n0 + r.len).all(|f| dist(&a, f, &b, f + use_d) < SAME)
        });
        if join {
            let last = merged.last_mut().unwrap();
            let end = r.n0 + r.len;
            if r.len > last.best { last.best = r.len; last.o0 = last.n0 + d; }
            last.len = end - last.n0;
        } else { merged.push(M { n0: r.n0, o0: r.o0, len: r.len, best: r.len }); }
    }
    // A slow or still shot matches a frame or two off. A shot that starts (or ends) on a cut in the new picture
    // starts on one in the old, so the shift that lines up the cuts wins.
    let cut_at = |fr: &Frames, f: i64| f <= 0 || f >= fr.n || dist(fr, f, fr, f - 1) >= SAME;
    for r in &mut merged {
        let score = |k: i64| -> i32 {
            if r.o0 + k < 0 || r.o0 + k + r.len > b.n { return -1; }
            // A shift that no longer shows the same picture is never a better line-up (a still shot's is).
            if k != 0 && !(0..r.len).all(|i| dist(&a, r.n0 + i, &b, r.o0 + k + i) < SAME) { return -1; }
            (cut_at(&a, r.n0) && cut_at(&b, r.o0 + k)) as i32 + (cut_at(&a, r.n0 + r.len) && cut_at(&b, r.o0 + k + r.len)) as i32
        };
        let (mut shift, mut top) = (0, score(0));
        for k in [-1, 1, -2, 2] { let s = score(k); if s > top { top = s; shift = k; } }
        r.o0 += shift;
    }
    added.retain(|(n0, len)| !merged.iter().any(|r| *n0 >= r.n0 && n0 + len <= r.n0 + r.len));
    // The spine: the most frames whose old places keep their order without overlapping; the rest moved.
    let mut best = vec![0i64; merged.len()];
    let mut prev = vec![-1i64; merged.len()];
    for i in 0..merged.len() {
        best[i] = merged[i].len;
        for j in 0..i {
            if merged[j].o0 + merged[j].len <= merged[i].o0 && best[j] + merged[i].len > best[i] { best[i] = best[j] + merged[i].len; prev[i] = j as i64; }
        }
    }
    let mut spine = std::collections::HashSet::new();
    let top = best.iter().copied().max();
    let mut at = top.and_then(|m| best.iter().position(|b| *b == m)).map_or(-1, |i| i as i64);
    while at >= 0 { spine.insert(at as usize); at = prev[at as usize]; }
    let out: Vec<Run> = merged.iter().enumerate().map(|(i, r)| Run { n0: r.n0, o0: r.o0, len: r.len, moved: !spine.contains(&i) }).collect();
    // Added stretches side by side are one.
    added.sort_by_key(|x| x.0);
    let mut adds: Vec<(i64, i64)> = vec![];
    for (n0, len) in added {
        match adds.last_mut() {
            Some(last) if last.0 + last.1 >= n0 => last.1 = last.1.max(n0 + len - last.0),
            _ => adds.push((n0, len)),
        }
    }
    // Old frames no run shows.
    let mut shown = vec![false; b.n as usize];
    for r in &out { for f in r.o0.max(0)..(r.o0 + r.len).min(b.n) { shown[f as usize] = true; } }
    let mut removed = vec![];
    let mut f = 0usize;
    while f < shown.len() {
        if shown[f] { f += 1; continue; }
        let s = f;
        while f < shown.len() && !shown[f] { f += 1; }
        removed.push((s as i64, (f - s) as i64));
    }
    Ok(Comparison { runs: out, added: adds, removed, old_frames: b.n, new_frames: a.n })
}

fn tick_of(song: &Song, secs: f64) -> f64 {
    match &song.tempo { Some(m) => m.tick_at(secs * song.rate.max(1.0)), None => secs * song.bpm.max(1.0) / 60.0 * PPQ }
}

impl Editor {
    /// Conform to the new cut. `fps` is the picture's rate and `at` where its first frame plays (seconds); `c` was made
    /// at that rate. Every edit is its own commit, so call it inside `tx` to make one undo step. False (with `refused`
    /// noted) when a track is protected: nothing is changed, since song-wide time edits wait until none is.
    pub fn conform(&mut self, c: &Comparison, fps: f64, at: f64) -> bool {
        if self.time_shut() { return false; }
        let song = self.song();
        let tick_at = |secs: f64| (tick_of(&song, secs) - 1e-6).ceil();
        // The first whole tick at or after a frame of the picture.
        let f = |frame: i64| tick_at(at + frame as f64 / fps);
        let mut spine: Vec<Run> = c.runs.iter().filter(|r| !r.moved).copied().collect();
        let mut moved: Vec<Run> = c.runs.iter().filter(|r| r.moved).copied().collect();
        spine.sort_by_key(|r| r.n0);
        moved.sort_by_key(|r| r.n0);
        // Comments and sections on a moved shot go where the shot goes.
        let on_moved = |list: Vec<(String, f64)>| -> Vec<(String, f64)> {
            let mut out = vec![];
            for r in &moved {
                let (s, e, to) = (f(r.o0), f(r.o0 + r.len), f(r.n0));
                for (id, t) in &list { if *t >= s && *t < e { out.push((id.clone(), to + (t - s))); } }
            }
            out
        };
        let notes = on_moved(self.time_comments().into_iter().map(|(id, s, _)| { let t = s + self.shift_of(&id); (id, t) }).collect());
        let marks = on_moved(song.markers.iter().map(|m| (m.id.clone(), m.tick)).collect());
        // Delete Time keeps one section of a stretch it takes out: the others on a moved shot are made again from these.
        let kept: Vec<(String, String, Option<f64>, Option<bool>)> = {
            let map = self.doc.get_map("markers");
            marks.iter().filter_map(|(id, _)| {
                let m = song.markers.iter().find(|m| &m.id == id)?;
                let lock = match getv(&map, id) { Some(LoroValue::Map(v)) => match v.get("lock") { Some(LoroValue::Bool(b)) => Some(*b), _ => None }, _ => None };
                Some((id.clone(), m.name.clone(), m.color, lock))
            }).collect()
        };
        let song_end = song.clips.iter().map(|c| c.span.s + length_ticks(&song, c)).fold(0.0, f64::max);
        let end = [song_end, f(c.old_frames), f(c.new_frames)].into_iter().chain(song.markers.iter().map(|m| m.tick)).fold(0.0, f64::max) + tick_of(&song, 60.0);
        // 1. Moved shots' audio waits past the end of the project.
        let mut hold = end;
        let mut holds: Vec<(Run, f64, f64)> = vec![]; // (run, where it waits, its length in ticks)
        for r in &moved {
            let (s, e) = (f(r.o0), f(r.o0 + r.len));
            self.copy_range(s, e, hold, None, true);
            holds.push((*r, hold, e - s));
            hold += e - s;
        }
        let hold_start = end;
        // 2. From the end back: the old picture's frames between the shots that kept their order go, the new picture's come in.
        // Each gap's room is worked out from the front so every kept shot starts on its own frame of the new cut (rounding
        // to whole ticks never adds up from gap to gap); the end of the picture counts as a shot that stays.
        let mut gaps: Vec<(f64, f64, f64)> = vec![]; // (where, ticks taken out, ticks put in)
        let mut moved_by = 0.0; // how far the shot before this gap has moved, in ticks
        for i in 0..=spine.len() {
            let old_a = if i == 0 { 0 } else { spine[i - 1].o0 + spine[i - 1].len };
            let (old_b, new_b) = if i == spine.len() { (c.old_frames, c.new_frames) } else { (spine[i].o0, spine[i].n0) };
            let pos = f(old_a);
            let out = if old_b > old_a { f(old_b) - pos } else { 0.0 };
            let put = (f(new_b) - f(old_b) - moved_by + out).max(0.0);
            moved_by += put - out;
            gaps.push((pos, out, put));
        }
        let mut net = 0.0;
        for (pos, out, put) in gaps.into_iter().rev() {
            if out > 0.0 { self.delete_time(pos, pos + out); net -= out; }
            if put > 0.0 { self.insert_time(pos, put); net += put; }
        }
        // 3. Moved shots into their places: in at the new picture's frames, and the room made for them in step 2 goes.
        let mut drift = net;
        for (r, wait, ticks) in &holds {
            let (to, room) = (f(r.n0), f(r.n0 + r.len) - f(r.n0));
            self.copy_range(wait + drift, wait + drift + ticks, to, None, true);
            self.delete_time(to + ticks, to + ticks + room);
            drift += ticks - room;
        }
        // 4. The waiting area goes, and the comments and sections on moved shots land with them.
        if !holds.is_empty() { self.delete_time(hold_start + drift, hold + drift); }
        if !notes.is_empty() { self.place_comments(&notes); }
        let have: std::collections::HashSet<String> = self.song().markers.iter().map(|m| m.id.clone()).collect();
        for (id, name, color, lock) in &kept {
            if have.contains(id) { continue; }
            let v = self.put_marker(id, 0.0, name);
            if let Some(c) = color { v.insert("color", lnum(*c)).unwrap(); }
            if let Some(l) = lock { v.insert("lock", *l).unwrap(); }
        }
        for (id, tick) in &marks { self.set_marker(id, Some(*tick), None, None); }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::edit::clips::NewClip;
    use serde_json::json;

    const FPS: f64 = 24.0;
    /// 120 bpm, 48 kHz: a frame of the picture is 80 ticks, so every frame lands on a whole tick.
    fn fresh() -> Editor {
        let doc = loro::LoroDoc::new();
        doc.set_peer_id(1).unwrap();
        let meta = doc.get_map("meta");
        meta.insert("bpm", 120).unwrap();
        meta.insert("rate", 48000).unwrap();
        doc.commit();
        Editor::new(doc, None, "u1", Env::fixed(1_700_000_000_000.0))
    }
    fn f(frame: i64) -> f64 { frame as f64 * 80.0 }
    /// One track per shot with one clip as long as the shot, a section at its start; (track id, clip start) after.
    fn shots(e: &mut Editor, shots: &[(i64, i64)]) -> Vec<String> {
        e.add_file("h", "shot", 48000.0 * 10.0, None, false);
        let mut tracks = vec![];
        for (i, (from, len)) in shots.iter().enumerate() {
            let t = e.add_track(&format!("T{i}"), None, None);
            e.add_clip(NewClip::audio(&t, f(*from), "h", *len as f64 * 2000.0, "c"), false); // 2000 samples = 1 frame at 24 fps
            e.add_marker(f(*from), &format!("S{i}"));
            tracks.push(t);
        }
        e.commit();
        tracks
    }
    fn start_of(e: &Editor, track: &str) -> Vec<f64> {
        let mut v: Vec<f64> = e.song().clips.iter().filter(|c| c.span.t == track).map(|c| c.span.s).collect();
        v.sort_by(f64::total_cmp);
        v
    }
    fn mark(e: &Editor, name: &str) -> f64 { e.song().markers.iter().find(|m| m.name == name).unwrap().tick }
    fn run(n0: i64, o0: i64, len: i64, moved: bool) -> Run { Run { n0, o0, len, moved } }

    #[test]
    fn a_shot_taken_out_takes_its_audio_and_the_rest_comes_up() {
        let mut e = fresh();
        let t = shots(&mut e, &[(0, 48), (48, 48), (96, 48)]);
        let c = Comparison { runs: vec![run(0, 0, 48, false), run(48, 96, 48, false)], added: vec![], removed: vec![(48, 48)], old_frames: 144, new_frames: 96 };
        e.tx("Conform", |e| assert!(e.conform(&c, FPS, 0.0)));
        assert_eq!(start_of(&e, &t[0]), vec![f(0)]);
        assert!(start_of(&e, &t[1]).is_empty());
        assert_eq!(start_of(&e, &t[2]), vec![f(48)]);
        assert_eq!(mark(&e, "S2"), f(48));
        // One undo puts everything back.
        e.undo();
        assert_eq!(start_of(&e, &t[1]), vec![f(48)]);
        assert_eq!(start_of(&e, &t[2]), vec![f(96)]);
        assert_eq!(mark(&e, "S2"), f(96));
    }

    #[test]
    fn new_picture_gets_silence_and_later_shots_go_later() {
        let mut e = fresh();
        let t = shots(&mut e, &[(0, 48), (48, 48)]);
        // 24 new frames in front of the first shot, 12 more between the two.
        let c = Comparison { runs: vec![run(24, 0, 48, false), run(84, 48, 48, false)], added: vec![(0, 24), (72, 12)], removed: vec![], old_frames: 96, new_frames: 132 };
        e.tx("Conform", |e| assert!(e.conform(&c, FPS, 0.0)));
        assert_eq!(start_of(&e, &t[0]), vec![f(24)]);
        assert_eq!(start_of(&e, &t[1]), vec![f(84)]);
        assert_eq!(mark(&e, "S1"), f(84));
    }

    #[test]
    fn a_moved_shot_takes_its_audio_comment_and_section_along() {
        let mut e = fresh();
        let t = shots(&mut e, &[(0, 48), (48, 24), (72, 48)]);
        // A comment in the middle of the short shot.
        let id = e.add_comment(&json!({ "k": "time", "s": f(60), "e": null, "track": null }), "tighten this", &[], None).unwrap();
        // The short shot (old 48..72) now comes first: B A C.
        let c = Comparison { runs: vec![run(0, 48, 24, true), run(24, 0, 48, false), run(72, 72, 48, false)], added: vec![], removed: vec![], old_frames: 120, new_frames: 120 };
        e.tx("Conform", |e| assert!(e.conform(&c, FPS, 0.0)));
        assert_eq!(start_of(&e, &t[1]), vec![f(0)]);
        assert_eq!(start_of(&e, &t[0]), vec![f(24)]);
        assert_eq!(start_of(&e, &t[2]), vec![f(72)]);
        assert_eq!(mark(&e, "S1"), f(0));
        assert_eq!(mark(&e, "S0"), f(24));
        let now = e.time_comments().into_iter().find(|(i, _, _)| *i == id).map(|(i, s, _)| s + e.shift_of(&i)).unwrap();
        assert_eq!(now, f(12), "12 frames into the shot, which now starts at 0");
        // Nothing is left past the end: the waiting area is gone and no clip was added or lost.
        assert_eq!(e.song().clips.len(), 3);
    }

    #[test]
    fn every_section_and_take_on_a_moved_shot_goes_along() {
        let mut e = fresh();
        let t = shots(&mut e, &[(0, 48), (48, 24), (72, 48)]);
        // Two more sections and a take on the short shot (old 48..72).
        let (x, y) = (e.add_marker(f(52), "X"), e.add_marker(f(60), "Y"));
        e.set_marker_lock(std::slice::from_ref(&y), true);
        let lane = e.add_lane(&t[1], "Take 1", "u1", "mic", false);
        e.add_clip(NewClip { lane: Some(lane.clone()), ..NewClip::audio(&t[1], f(48), "h", 24.0 * 2000.0, "take") }, false);
        e.commit();
        let c = Comparison { runs: vec![run(0, 48, 24, true), run(24, 0, 48, false), run(72, 72, 48, false)], added: vec![], removed: vec![], old_frames: 120, new_frames: 120 };
        e.tx("Conform", |e| assert!(e.conform(&c, FPS, 0.0)));
        assert_eq!((mark(&e, "S1"), mark(&e, "X"), mark(&e, "Y")), (f(0), f(4), f(12)));
        let song = e.song();
        assert!(song.markers.iter().find(|m| m.id == y).is_some_and(|m| m.time), "the lock stays");
        assert!(song.markers.iter().any(|m| m.id == x));
        let takes: Vec<f64> = song.clips.iter().filter(|c| c.lane.as_deref() == Some(lane.as_str())).map(|c| c.span.s).collect();
        assert_eq!(takes, vec![f(0)], "the take moves with its shot");
    }

    #[test]
    fn a_protected_track_holds_conform_back_whole() {
        let mut e = fresh();
        let t = shots(&mut e, &[(0, 48), (48, 48), (96, 48)]);
        let id = e.add_comment(&json!({ "k": "time", "s": f(100), "e": null, "track": null }), "here", &[], None).unwrap();
        e.set_protected(std::slice::from_ref(&t[0]), true, "Anna");
        let c = Comparison { runs: vec![run(0, 96, 48, true), run(48, 0, 48, false)], added: vec![], removed: vec![(48, 48)], old_frames: 144, new_frames: 96 };
        assert!(!e.conform(&c, FPS, 0.0));
        assert!(e.refused.take().is_some_and(|r| r.by == "Anna"));
        assert_eq!((start_of(&e, &t[1]), start_of(&e, &t[2])), (vec![f(48)], vec![f(96)]));
        assert_eq!(mark(&e, "S2"), f(96));
        let now = e.time_comments().into_iter().find(|(i, _, _)| *i == id).map(|(i, s, _)| s + e.shift_of(&i)).unwrap();
        assert_eq!(now, f(100), "comments stay too");
    }

    #[test]
    fn kept_shots_land_on_their_frames_at_29_97() {
        // 120 bpm at 29.97 fps: a frame is 64.06 ticks, so each gap's room rounds. Ten shots, a new frame before each.
        let mut e = fresh();
        let fps = 30000.0 / 1001.0;
        let fr = |n: i64| (n as f64 / fps * 1920.0 - 1e-6).ceil();
        e.add_file("h", "shot", 48000.0 * 60.0, None, false);
        let tr = e.add_track("T", None, None);
        for k in 0..10 { e.add_clip(NewClip::audio(&tr, fr(k * 30), "h", 1000.0, "c"), false); }
        e.commit();
        let runs: Vec<Run> = (0..10).map(|k| run(k * 31 + 1, k * 30, 30, false)).collect();
        let added: Vec<(i64, i64)> = (0..10).map(|k| (k * 31, 1)).collect();
        let c = Comparison { runs, added, removed: vec![], old_frames: 300, new_frames: 310 };
        e.tx("Conform", |e| assert!(e.conform(&c, fps, 0.0)));
        let want: Vec<f64> = (0..10).map(|k| fr(k * 31 + 1)).collect();
        assert_eq!(start_of(&e, &tr), want);
    }

    #[test]
    fn a_comparison_of_the_same_cut_is_unchanged() {
        let c = Comparison { runs: vec![run(0, 0, 10, false)], old_frames: 10, new_frames: 10, ..Default::default() };
        assert!(c.unchanged());
        assert!(!Comparison { added: vec![(0, 1)], ..c.clone() }.unchanged());
    }
}
