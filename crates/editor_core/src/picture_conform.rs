//! Comparing two cuts of the picture, frame by frame (web arrange/conform.ts compareCuts). It works on frame
//! fingerprints (16 x 9 brightness per frame, 0..255: the app's `print_of`), so the files are read once and nothing
//! leaves the computer. For each stretch of the new cut it finds the stretch of the old cut it shows: from a frame in
//! the middle it looks for the old frames that look the same, then walks out frame by frame while they still agree.
//! What's left over is looked at the same way until every frame of the new cut is a run or new picture. Old frames no
//! run shows were taken out. The runs that keep their order are the cut's spine; the others moved. Brightness is
//! evened out first, so a regrade between cuts still matches. `project::edit::conform` applies the result.
pub use project::edit::conform::{Comparison, Run};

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
        if let Some(k) = cands.iter().find(|c| c.0 - mid == near) && !tried.iter().any(|t| t.0 == k.0) { tried.push(*k); }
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
            (last.n0 + last.len..r.n0).all(|f| dist(&a, f, &b, f + use_d) < SAME)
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

/// One line of the Conform sheet: what changed, where in the new cut it is (`at`, frames), and what kind.
#[derive(Clone, Debug, PartialEq)]
pub struct Change { pub kind: Kind, pub at: i64, pub text: String }
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind { Shift, Added, Removed, Moved }

/// "2 s 6 f", "12 frames".
pub fn fmt_len(frames: i64, fps: f64) -> String {
    let n = crate::panels::timecode::nominal(fps).max(1);
    let (s, f) = (frames / n, frames % n);
    if s > 0 { format!("{s} s{}", if f > 0 { format!(" {f} f") } else { String::new() }) } else { format!("{f} frame{}", if f == 1 { "" } else { "s" }) }
}

/// The sheet's lines (pictureEdit.ts changesOf): shifts of the spine, new picture, moved shots and taken-out picture,
/// each with the timecode of the old and the new cut in full. `tc_old` and `tc_new` are the first frames' timecodes.
pub fn changes_of(c: &Comparison, rate: crate::panels::timecode::Rate, tc_old: f64, tc_new: f64, from_label: &str) -> Vec<Change> {
    use crate::panels::timecode::frames_to_tc;
    let fps = rate.fps;
    let new_tc = |f: i64| frames_to_tc(tc_new + f as f64, rate);
    let old_tc = |f: i64| frames_to_tc(tc_old + f as f64, rate);
    let mut out = vec![];
    let mut was = 0;
    for run in c.runs.iter().filter(|r| !r.moved) {
        let by = run.n0 - run.o0;
        if by != was {
            out.push(Change { kind: Kind::Shift, at: run.n0, text: format!("From {} the picture is {} {} than in {from_label}, where it was at {}", new_tc(run.n0), fmt_len(by.abs(), fps), if by > 0 { "later" } else { "earlier" }, old_tc(run.o0)) });
        }
        was = by;
    }
    for (n0, len) in &c.added { out.push(Change { kind: Kind::Added, at: *n0, text: format!("New picture at {}, {}", new_tc(*n0), fmt_len(*len, fps)) }); }
    for run in c.runs.iter().filter(|r| r.moved) {
        out.push(Change { kind: Kind::Moved, at: run.n0, text: format!("Moved: {} from {} in {from_label} to {}", fmt_len(run.len, fps), old_tc(run.o0), new_tc(run.n0)) });
    }
    for (o0, len) in &c.removed {
        // Listed where it was cut out: after the run that showed the frames before it.
        let before = c.runs.iter().rfind(|r| !r.moved && r.o0 + r.len <= *o0);
        out.push(Change { kind: Kind::Removed, at: before.map_or(0, |b| b.n0 + b.len), text: format!("Taken out: {} of {from_label} at {}", fmt_len(*len, fps), old_tc(*o0)) });
    }
    out.sort_by(|a, b| a.at.cmp(&b.at).then_with(|| (a.kind != Kind::Removed).cmp(&(b.kind != Kind::Removed))));
    out
}

/// What the Conform sheet shows and what Conform applies: the cuts' names, the picture's rate and where it played
/// (`at`, seconds: Spot Video after the comparison makes it stale), the comparison and its lines.
#[derive(Clone, Debug, PartialEq)]
pub struct Report { pub from_label: String, pub to_label: String, pub to_id: String, pub fps: f64, pub at: f64, pub comparison: Comparison, pub changes: Vec<Change> }

/// A cut's name in the list of cuts (model.ts versionLabel): "v3" when its file name says so ("Reel 1 v3.mov", "cut_ver02"),
/// else "Cut n" by its place in the list (`i` from 0).
pub fn version_label(name: &str, i: usize) -> String {
    let stem = name.rsplit_once('.').map_or(name, |(s, _)| s);
    let b: Vec<char> = stem.chars().collect();
    for at in 0..b.len() {
        if !(b[at] == 'v' || b[at] == 'V') || (at > 0 && b[at - 1].is_alphanumeric() && b[at - 1].is_ascii()) { continue; }
        let word: String = b[at + 1..].iter().take(6).collect::<String>().to_lowercase();
        let skip = if word.starts_with("ersion") { 7 } else if word.starts_with("er") { 3 } else { 1 };
        for skip in [skip, 1] {
            let mut j = at + skip;
            if b.get(j).is_some_and(|c| " _.-".contains(*c)) { j += 1; }
            let digits: String = b[j.min(b.len())..].iter().take_while(|c| c.is_ascii_digit()).collect();
            if (1..=4).contains(&digits.len()) { return format!("v{}", digits.parse::<u32>().unwrap_or(0)); }
        }
    }
    format!("Cut {}", i + 1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::panels::timecode::RATES;

    /// A made-up shot: each frame has its own pattern (a moving bar), so frames differ from each other but a shot played
    /// again looks the same. `seed` makes the shot, `i` the frame in it.
    fn frame(seed: u32, i: u32) -> [f32; PRINT] {
        let mut p = [0f32; PRINT];
        let mut h = seed.wrapping_mul(2654435761).wrapping_add(12345);
        for (k, v) in p.iter_mut().enumerate() {
            h = h.wrapping_mul(1664525).wrapping_add(1013904223);
            let base = ((h >> 16) % 200) as f32 + 20.0;
            // Slow motion inside the shot: a bar sweeping across.
            let (x, y) = ((k % 16) as u32, (k / 16) as u32);
            *v = if x == (i / 3) % 16 && y < 9 { (base + 40.0).min(255.0) } else { base };
        }
        p
    }
    /// shots: (seed, frames). Returns the prints of a cut made of them.
    fn cut(shots: &[(u32, u32)]) -> Vec<(i64, [f32; PRINT])> {
        let mut out = vec![];
        let mut n = 0i64;
        for (seed, len) in shots { for i in 0..*len { out.push((n, frame(*seed, i))); n += 1; } }
        out
    }
    fn go(old: &[(u32, u32)], new: &[(u32, u32)]) -> Comparison { compare_cuts(&cut(old), &cut(new), 24.0, &[]).unwrap() }

    #[test]
    fn a_cut_is_named_by_its_file() {
        assert_eq!(version_label("Reel 1 v3.mov", 0), "v3");
        assert_eq!(version_label("film_ver02.mp4", 0), "v2");
        assert_eq!(version_label("Final-version 12.mov", 4), "v12");
        assert_eq!(version_label("movie.mov", 1), "Cut 2");
        assert_eq!(version_label("have2.mov", 0), "Cut 1");
    }

    #[test]
    fn the_same_cut_is_unchanged() {
        let c = go(&[(1, 48), (2, 48), (3, 48)], &[(1, 48), (2, 48), (3, 48)]);
        assert!(c.unchanged(), "{c:?}");
        assert_eq!((c.old_frames, c.new_frames), (144, 144));
    }

    #[test]
    fn a_shot_added_at_the_front_pushes_everything_later() {
        let c = go(&[(1, 48), (2, 48)], &[(9, 24), (1, 48), (2, 48)]);
        assert!(!c.unchanged());
        assert_eq!(c.added, vec![(0, 24)]);
        assert!(c.removed.is_empty());
        assert!(c.runs.iter().all(|r| !r.moved));
        assert_eq!(c.runs.iter().map(|r| r.n0 - r.o0).collect::<Vec<_>>(), vec![24]); // both shots shift alike: one run
    }

    #[test]
    fn a_shot_taken_out_is_removed_and_the_rest_comes_up() {
        let c = go(&[(1, 48), (2, 48), (3, 48)], &[(1, 48), (3, 48)]);
        assert_eq!(c.removed, vec![(48, 48)]);
        assert!(c.added.is_empty());
        let by: Vec<i64> = c.runs.iter().map(|r| r.n0 - r.o0).collect();
        assert_eq!(by, vec![0, -48]);
    }

    #[test]
    fn a_shot_that_swapped_places_is_moved() {
        let c = go(&[(1, 48), (2, 24), (3, 48)], &[(2, 24), (1, 48), (3, 48)]);
        assert!(c.added.is_empty() && c.removed.is_empty(), "{c:?}");
        let moved: Vec<&Run> = c.runs.iter().filter(|r| r.moved).collect();
        assert_eq!(moved.len(), 1, "{c:?}");
        // The spine keeps the most frames in order: the 48-frame shots stay, the short one moved.
        assert_eq!((moved[0].n0, moved[0].o0, moved[0].len), (0, 48, 24));
    }

    #[test]
    fn a_regrade_still_matches() {
        let old = cut(&[(1, 40), (2, 40)]);
        // The whole new cut is 20 levels brighter: brightness is evened out first.
        let new: Vec<_> = old.iter().map(|(i, p)| (*i, p.map(|v| (v + 20.0).min(255.0)))).collect();
        let c = compare_cuts(&old, &new, 24.0, &[]).unwrap();
        assert!(c.unchanged(), "{c:?}");
    }

    #[test]
    fn the_sheet_lists_each_change_with_both_timecodes() {
        let c = go(&[(1, 48), (2, 24), (3, 48)], &[(9, 12), (1, 48), (3, 48)]);
        let r = RATES[1].2; // 24 fps
        let lines = changes_of(&c, r, 86400.0, 86400.0, "v1");
        let text: Vec<&str> = lines.iter().map(|l| l.text.as_str()).collect();
        assert!(text.contains(&"New picture at 01:00:00:00, 12 frames"), "{text:?}");
        assert!(text.iter().any(|t| t.starts_with("Taken out: 1 s of v1 at 01:00:02:00")), "{text:?}");
        assert!(text.iter().any(|t| t.starts_with("From 01:00:00:12 the picture is 12 frames later than in v1")), "{text:?}");
        assert_eq!(fmt_len(30, 24.0), "1 s 6 f");
        assert_eq!(fmt_len(1, 24.0), "1 frame");
    }

    #[test]
    fn a_flash_frame_is_new_picture_not_a_match() {
        // A white frame in the middle of a shot (the 2-pop's flash) is a change, not a match.
        let mut a = cut(&[(1, 30)]);
        a[15].1 = [255.0; PRINT];
        let b = cut(&[(1, 30)]);
        let c = compare_cuts(&b, &a, 24.0, &[]).unwrap();
        assert!(!c.unchanged(), "{c:?}");
        assert!(c.added.iter().any(|(n0, len)| *n0 <= 15 && 15 < n0 + len && *len <= 4), "{c:?}");
    }

    #[test]
    fn a_flash_in_a_short_stretch_is_the_only_new_frame() {
        // Cut marks around frames 12..19 make it a stretch of its own; only the flash at 15 is new, not all seven.
        let mut a = cut(&[(1, 30)]);
        a[15].1 = [255.0; PRINT];
        let c = compare_cuts(&cut(&[(1, 30)]), &a, 24.0, &[12.0 / 24.0, 19.0 / 24.0]).unwrap();
        assert_eq!(c.added, vec![(15, 1)], "{c:?}");
    }

    #[test]
    fn runs_never_point_past_the_old_picture() {
        let flat = |levels: &[f32]| -> Vec<(i64, [f32; PRINT])> { levels.iter().enumerate().map(|(i, v)| (i as i64, [*v; PRINT])).collect() };
        let c = compare_cuts(&flat(&[128.0, 0.0, 0.0, 255.0, 255.0]), &flat(&[0.0, 0.0, 255.0]), 24.0, &[]).unwrap();
        assert!(c.runs.iter().all(|r| r.o0 >= 0 && r.o0 + r.len <= c.old_frames), "{c:?}");
    }
}
