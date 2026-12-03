//! Clip editing the old web app did and the native one lacked (web main.tsx rolling edit, loop corner `repeat` drag,
//! `rangeTrack`, `toTransient`, `spot`, `insertMidiClip`, and midiOps `importMid`): the plans, in ticks or beats, with no
//! window. Each edit the window makes from them is one named Undo step (`EditDoc::roll`, `EditDoc::loop_clip`, ...).
use crate::edit::{EditDoc, MIN_LEN};
use crate::ranges::{Insert, TimeRange};
use project::edit::{length_ticks, src_to_ticks, ticks_to_src};
use project::types::{Clip, Song, Span};
use project::PPQ;

// ---------- rolling edit (Option-drag on an edge two clips share) ----------

/// The clip's span with its start (`left`) or end moved to `edge` ticks, the sound staying where it is. None when
/// nothing changes or the edge can't go there (before the sound's start, past the clip's other end).
pub fn trimmed_span(song: &Song, c: &Clip, left: bool, edge: f64) -> Option<Span> {
    if left {
        let dt = edge - c.span.s;
        if dt == 0.0 { return None; }
        let sgn = dt.signum();
        let mut cut = sgn * ticks_to_src(song, c, dt.abs(), c.span.o);
        if c.span.o + cut < 0.0 { cut = -c.span.o; } // not before the sound's start
        if cut >= c.span.n { return None; }
        let ticks = if cut == 0.0 { 0.0 } else { cut.signum() * src_to_ticks(song, c, cut.abs(), c.span.o) };
        Some(Span { t: c.span.t.clone(), s: c.span.s + ticks, o: c.span.o + cut, n: c.span.n - cut })
    } else {
        let len = edge - c.span.s;
        if len <= 0.0 { return None; }
        let mut n = ticks_to_src(song, c, len, c.span.o);
        if let (Some(h), false, None) = (&c.blob, c.midi, c.ml) { // not past the sound's end (a looping clip goes on)
            if let Some(f) = song.files.iter().find(|f| &f.hash == h) { n = n.min((f.frames - c.span.o).max(1.0)); }
        }
        if n == c.span.n { return None; }
        Some(Span { n: n.round(), ..c.span.clone() })
    }
}

/// Where the clip's edge is after `span`, in ticks.
fn edge_of(song: &Song, c: &Clip, span: &Span, left: bool) -> f64 {
    if left { span.s } else { length_ticks(song, &Clip { span: span.clone(), ..c.clone() }) + span.s }
}

/// The clip that meets `id`'s edge: on the same track and lane, its end where this one starts (`left`) or its start
/// where this one ends, within a tick, and not locked.
pub fn roll_partner(song: &Song, id: &str, left: bool) -> Option<String> {
    let c = song.clips.iter().find(|c| c.id == id)?;
    if c.lock { return None; }
    let edge = if left { c.span.s } else { c.span.s + length_ticks(song, c) };
    song.clips.iter().find(|x| {
        x.id != c.id && !x.lock && x.span.t == c.span.t && x.lane.as_deref().filter(|l| !l.is_empty()) == c.lane.as_deref().filter(|l| !l.is_empty())
            && (if left { x.span.s + length_ticks(song, x) } else { x.span.s } - edge).abs() <= 1.0
    }).map(|x| x.id.clone())
}

/// A rolling edit: the shared edge goes to `edge` ticks for both clips, `id` growing as `other` shrinks. Neither goes
/// past what its sound allows, so the edge stops where the more limited one does. (id's new span, other's new span).
pub fn roll_spans(song: &Song, id: &str, other: &str, left: bool, edge: f64) -> Option<(Span, Span)> {
    let a = song.clips.iter().find(|c| c.id == id)?;
    let b = song.clips.iter().find(|c| c.id == other)?;
    // The grabbed clip's edge is where it can reach; the partner follows it; the grabbed one follows back.
    let mut sa = trimmed_span(song, a, left, edge);
    let mut e = sa.as_ref().map_or(edge, |s| edge_of(song, a, s, left));
    let sb = trimmed_span(song, b, !left, e);
    let eb = sb.as_ref().map_or(e, |s| edge_of(song, b, s, !left));
    if (eb - e).abs() > 0.5 {
        e = eb;
        sa = trimmed_span(song, a, left, e);
    }
    let sb = trimmed_span(song, b, !left, e);
    let (sa, sb) = (sa?, sb?);
    // Neither shrinks to nothing.
    if length_ticks(song, &Clip { span: sa.clone(), ..(**a).clone() }) < MIN_LEN * PPQ || length_ticks(song, &Clip { span: sb.clone(), ..(**b).clone() }) < MIN_LEN * PPQ { return None; }
    Some((sa, sb))
}

impl EditDoc {
    /// Rolling edit: both clips' shared edge to `edge_beats`, one Undo step. False when nothing moved.
    pub fn roll(&mut self, id: &str, left: bool, edge_beats: f64) -> bool {
        let song = self.song();
        let Some(other) = roll_partner(&song, id, left) else { return false };
        let Some((sa, sb)) = roll_spans(&song, id, &other, left, (edge_beats * PPQ).round()) else { return false };
        self.ed.tx("Rolling Edit", |e| { e.set_span(id, sa, false); e.set_span(&other, sb, false); e.commit(); });
        self.dirty = true;
        true
    }
    /// The loop corner let go: the clip repeats end to end up to `end_beats`, the last repeat cut short (Logic's loop
    /// pointer); the repeats it had are replaced. One Undo step. The repeats' ids.
    pub fn loop_clip(&mut self, id: &str, end_beats: f64) -> Vec<String> {
        let end = (end_beats * PPQ).round();
        let r = self.ed.tx("Repeat Clip", |e| e.loop_clip(id, end));
        self.dirty = true;
        r
    }
}

/// The repeats a loop corner dragged to `end` (beats) would make: (start, length) in beats, the last cut short. The
/// clip's own end is where the first one starts.
pub fn repeat_places(start: f64, len: f64, end: f64) -> Vec<(f64, f64)> {
    let mut out = vec![];
    let mut s = start + len;
    while len > 0.0 && s < end - 1e-6 && out.len() < project::edit::loopclip::MAX_REPEATS {
        out.push((s, len.min(end - s)));
        s += len;
    }
    out
}

/// A loop corner dragged: the end (beats), snapped, never before the clip's own end.
pub fn repeat_end(start: f64, len: f64, raw_beats: f64, step: Option<f64>) -> f64 {
    let e = start + len + raw_beats;
    let e = match step { Some(s) => crate::edit::snap(e, s), None => e };
    e.max(start + len)
}

// ---------- move the selected time to the track above or below ----------

/// Control+P and Control+;: the selected time on the track above (`dir` -1) or below (1); several tracks move together.
/// None at the top or bottom.
pub fn shift_range(r: &TimeRange, rows: &[String], dir: isize) -> Option<TimeRange> {
    let idx: Vec<usize> = r.tracks.iter().filter_map(|t| rows.iter().position(|x| x == t)).collect();
    let (a, b) = (*idx.iter().min()?, *idx.iter().max()?);
    if (a as isize + dir) < 0 || (b as isize + dir) as usize >= rows.len() { return None; }
    let (a, b) = ((a as isize + dir) as usize, (b as isize + dir) as usize);
    Some(TimeRange { s: r.s, e: r.e, tracks: rows[a..=b].to_vec() })
}

/// Control+Shift+P and Control+Shift+;: the selected time takes in the track above (`dir` -1) or below (1). None when
/// there is no track that way.
pub fn grow_range(r: &TimeRange, rows: &[String], dir: isize) -> Option<TimeRange> {
    let idx: Vec<usize> = r.tracks.iter().filter_map(|t| rows.iter().position(|x| x == t)).collect();
    let (mut a, mut b) = (*idx.iter().min()?, *idx.iter().max()?);
    if dir < 0 { if a == 0 { return None; } a -= 1; } else { if b + 1 >= rows.len() { return None; } b += 1; }
    Some(TimeRange { s: r.s, e: r.e, tracks: rows[a..=b].to_vec() })
}

/// ... and the insert line, with no time selected.
pub fn shift_insert(i: &Insert, rows: &[String], dir: isize) -> Option<Insert> {
    let at = rows.iter().position(|x| *x == i.track)? as isize + dir;
    if at < 0 || at as usize >= rows.len() { return None; }
    Some(Insert { tick: i.tick, track: rows[at as usize].clone() })
}

// ---------- go to the next or previous hit, select to it ----------

/// Every place the playhead can stop on these tracks: each clip's start and end and each hit inside it (a file's
/// onsets, in the file's frames; `found` gives them). Err with a clip's name while its file's hits aren't known.
pub fn hit_stops<'a>(song: &Song, tracks: &[String], found: impl Fn(&str) -> Option<&'a [f64]>) -> Result<Vec<f64>, String> {
    let mut out = vec![];
    for c in &song.clips {
        if c.lane.as_deref().is_some_and(|l| !l.is_empty()) || !tracks.contains(&c.span.t) { continue; }
        let (c0, c1) = (c.span.s, c.span.s + length_ticks(song, c));
        out.push(c0.round());
        out.push(c1.round());
        let Some(blob) = c.blob.as_deref().filter(|_| c.notes.is_none()) else { continue };
        let onsets = found(blob).ok_or_else(|| c.name.clone())?;
        for f in onsets.iter().copied().filter(|f| *f > c.span.o && *f < c.span.o + c.span.n) {
            out.push((c0 + src_to_ticks(song, c, f - c.span.o, c.span.o)).round());
        }
    }
    Ok(out)
}

/// The nearest stop after (`dir` 1) or before (-1) `from`, a tick clear of it.
pub fn next_stop(stops: &[f64], from: f64, dir: i32) -> Option<f64> {
    stops.iter().copied().filter(|t| if dir > 0 { *t > from + 1.0 } else { *t < from - 1.0 })
        .min_by(|a, b| if dir > 0 { a.total_cmp(b) } else { b.total_cmp(a) })
}

/// Select to Next or Previous Hit: the selected time grown to `to` (its far edge from `to` kept), or from `from`.
pub fn extend_to(range: Option<&TimeRange>, tracks: &[String], from: f64, to: f64, dir: i32) -> TimeRange {
    let (a, b) = match range {
        Some(r) => if dir > 0 { (r.s, to) } else { (to, r.e) },
        None => (from.min(to), from.max(to)),
    };
    TimeRange { s: a.min(b), e: a.max(b), tracks: tracks.to_vec() }
}

/// Where the next hit is looked for from: the selected time's far end when growing it, else the playhead.
pub fn hit_from(range: Option<&TimeRange>, extend: bool, playhead: f64, dir: i32) -> f64 {
    match range { Some(r) if extend => if dir > 0 { r.e } else { r.s }, _ => playhead }
}

// ---------- Spot Clip ----------

/// Spot Clip…'s typed start, in ticks: a position ("17.2.3", "9"), a time ("1:23.5") or, with a picture, its timecode
/// ("01:00:05:12", from the picture's first frame).
pub fn parse_spot_start(song: &Song, text: &str) -> Option<f64> {
    let map = song.tempo.as_ref()?;
    let t = text.trim();
    let secs = if song.picture.video.is_some() && (t.matches(':').count() >= 2 || t.contains(';')) {
        let video = song.picture.video.as_ref()?;
        let rate = crate::picture_edit::nearest_rate(song.picture.rate.as_ref()?.get(0)?.as_f64()?, song.picture.rate.as_ref()?.get(1)?.as_bool().unwrap_or(false));
        let frames = crate::panels::timecode::tc_to_frames(t, rate)? - video["tc"].as_f64().unwrap_or(0.0);
        song.picture.at + frames / rate.fps
    } else { crate::picture_edit::parse_spot(t, map, song.rate)? };
    (secs.is_finite() && secs >= 0.0).then(|| map.tick_at(secs * song.rate.max(1.0)).round())
}

/// Spot: how far the picked clips move (ticks) so the first one starts at `to`, never before 0.
pub fn spot_shift(starts: &[f64], to: f64) -> f64 {
    let first = starts.iter().copied().fold(f64::INFINITY, f64::min);
    if !first.is_finite() { return 0.0; }
    to.max(0.0) - first
}

// ---------- Spot to Original Time Stamp ----------

/// Where a clip's first sample was recorded, seconds since midnight: its file's BWF time stamp plus where in the file
/// it starts (web main.tsx `stampOf`). None for a clip whose file has no stamp.
pub fn stamp_of(song: &Song, c: &Clip) -> Option<f64> {
    let h = c.blob.as_ref()?;
    let f = song.files.iter().find(|f| &f.hash == h)?;
    Some(f.stamp? + c.span.o / song.rate.max(1.0))
}

/// The project's Start Timecode as Set Start Timecode shows it (hh:mm:ss:ff), for the lines below.
fn start_tc_text(song: &Song, start: f64) -> String {
    let fps = song.picture.start_tc.as_ref().or_else(|| song.meta_extra.get("startTc")).and_then(|v| v.get(1)?.as_f64()).unwrap_or(25.0);
    let rate = crate::picture_edit::nearest_rate(fps, false);
    crate::panels::timecode::frames_to_tc((start * rate.fps).round(), rate)
}

/// Pro Tools' Spot to Original Time Stamp (web main.tsx `spotToStamp`): each of `clips` back at its recorded time,
/// counted from the project's Start Timecode (`start`, seconds since midnight). The moves (same track, new start in
/// ticks) and the line the info bar shows: how many went, and why the others didn't (recorded before the project's
/// start, or no time stamp).
/// Whether Spot to Original Time Stamp can move any of `clips` (the menu item's state for the whole selection).
pub fn any_stamped(song: &Song, clips: &[&Clip]) -> bool { clips.iter().any(|c| c.lane.is_none() && stamp_of(song, c).is_some()) }

pub fn spot_to_stamp(song: &Song, clips: &[Clip], start: f64) -> (Vec<project::edit::Move>, String) {
    let Some(map) = song.tempo.as_ref() else { return (vec![], String::new()) };
    let (mut moves, mut before, mut none, mut locked) = (vec![], 0, 0, 0);
    for c in clips {
        if c.lock && stamp_of(song, c).is_some() { locked += 1; continue; }
        let Some(at) = stamp_of(song, c) else { none += 1; continue };
        if at < start - 1e-6 { before += 1; continue; }
        let s = map.tick_at((at - start) * song.rate).round();
        moves.push(project::edit::Move { id: c.id.clone(), span: Span { s, ..c.span.clone() }, lane: None });
    }
    let n = moves.len();
    let done = match n { 0 => String::new(), 1 => "Spotted 1 clip to the time it was recorded.".into(), n => format!("Spotted {n} clips to the time they were recorded.") };
    let mut why = vec![];
    if before > 0 {
        let who = if before == 1 { "1 clip was".to_string() } else { format!("{before} clips were") };
        why.push(format!("{who} recorded before the project's start ({}): set an earlier Start Timecode (File › Set Start Timecode…)", start_tc_text(song, start)));
    }
    if none > 0 { why.push(if none == 1 { "1 clip has no time stamp".to_string() } else { format!("{none} clips have no time stamp") }); }
    if locked > 0 { why.push(crate::clipverbs::locked_words(locked)); }
    let why = why.join("; ");
    let why = if why.is_empty() { why } else { format!("{}{}.", why[..1].to_uppercase(), &why[1..]) };
    let line = [done, why].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join(" ");
    (moves, line)
}

// ---------- Insert MIDI Clip ----------

/// Where Insert MIDI Clip puts its clips: over the selected time on each selected MIDI track, else one bar at the
/// insert line on its track, else one bar at `at` (the playhead, snapped) on the selected track. (track, start, end).
pub fn midi_clip_places(song: &Song, range: Option<&TimeRange>, insert: Option<&Insert>, selected: Option<&str>, at: f64) -> Vec<(String, f64, f64)> {
    let bar = |t: f64| song.tempo.as_ref().map_or(PPQ * 4.0, |m| m.ticks_per_bar_at(t));
    let want: Vec<(String, f64, f64)> = match (range, insert, selected) {
        (Some(r), _, _) => r.tracks.iter().map(|t| (t.clone(), r.s, r.e)).collect(),
        (None, Some(i), _) => vec![(i.track.clone(), i.tick, i.tick + bar(i.tick))],
        (None, None, Some(t)) => vec![(t.to_string(), at, at + bar(at))],
        _ => vec![],
    };
    want.into_iter().filter(|(t, s, e)| e > s && song.tracks.iter().any(|x| &x.id == t && x.midi)).collect()
}

impl EditDoc {
    /// Insert MIDI Clip: empty MIDI clips at `places`, one Undo step. The clips' ids.
    pub fn insert_midi_clips(&mut self, places: &[(String, f64, f64)]) -> Vec<String> {
        let name = if places.len() > 1 { "Insert MIDI Clips" } else { "Insert MIDI Clip" };
        let r = self.ed.tx(name, |e| {
            let made: Vec<String> = places.iter().filter_map(|(t, s, end)| e.add_midi_clip(t, *s, end - s, None, &[], None, false)).collect();
            e.commit();
            made
        });
        self.dirty = true;
        r
    }
}

// ---------- .mid import ----------

/// A note read from a .mid: pitch, start and length in beats, velocity.
#[derive(Clone, Debug, PartialEq)]
pub struct SmfNote { pub p: i64, pub t: f64, pub d: f64, pub v: i64 }
/// A track of a .mid with notes: its name and notes.
#[derive(Clone, Debug, PartialEq)]
pub struct SmfPart { pub name: String, pub notes: Vec<SmfNote> }

/// Reads a Standard MIDI File (format 0 or 1): the tracks that hold notes. Times are in beats.
pub fn read_smf(b: &[u8]) -> Result<Vec<SmfPart>, String> {
    if b.len() < 14 || &b[0..4] != b"MThd" { return Err("not a MIDI file (no MThd)".into()); }
    let u32_at = |o: usize| u32::from_be_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]) as usize;
    let division = ((b[12] as u32) << 8) | b[13] as u32;
    if division & 0x8000 != 0 { return Err("this MIDI file counts SMPTE time, not beats: not supported".into()); }
    let per = if division == 0 { 480.0 } else { division as f64 };
    let mut at = 8 + u32_at(4);
    let mut parts = vec![];
    while at + 8 <= b.len() {
        let len = u32_at(at + 4);
        let (id, start) = (&b[at..at + 4], at + 8);
        let end = b.len().min(start + len);
        at = start + len;
        if id != b"MTrk" { continue; }
        let byte = |o: usize| b.get(o).copied().unwrap_or(0);
        let (mut o, mut tick, mut status, mut name) = (start, 0u64, 0u8, String::new());
        let mut open: std::collections::BTreeMap<usize, Vec<(u64, i64)>> = Default::default();
        let mut notes: Vec<SmfNote> = vec![];
        let vlq = |o: &mut usize| { let mut n: u64 = 0; loop { let x = byte(*o); *o += 1; n = (n << 7) | (x & 0x7f) as u64; if x & 0x80 == 0 || *o >= end { break; } } n };
        while o < end {
            tick = tick.saturating_add(vlq(&mut o));
            if byte(o) & 0x80 != 0 { status = byte(o); o += 1; } else if status == 0 { break; }
            let (ty, ch) = (status & 0xf0, (status & 0x0f) as usize);
            if status == 0xff {
                let meta = byte(o); o += 1;
                let n = vlq(&mut o) as usize;
                if meta == 0x03 && name.is_empty() { name = String::from_utf8_lossy(&b[o.min(b.len())..o.saturating_add(n).min(b.len())]).replace('\0', "").trim().to_string(); }
                o = o.saturating_add(n);
                if meta == 0x2f { break; }
                status = 0;
            } else if status == 0xf0 || status == 0xf7 { let n = vlq(&mut o) as usize; o = o.saturating_add(n); status = 0; }
            else if ty == 0x90 || ty == 0x80 {
                // Data bytes are 7-bit: a damaged file's byte of 0x80 or more doesn't become pitch 200 or velocity 234.
                let (p, vel) = ((byte(o) & 0x7f) as usize, (byte(o + 1) & 0x7f) as i64);
                o += 2;
                let k = ch * 128 + p;
                if ty == 0x90 && vel != 0 { open.entry(k).or_default().push((tick, vel)); }
                else if let Some(q) = open.get_mut(&k).filter(|q| !q.is_empty()) {
                    let (t0, v) = q.remove(0);
                    notes.push(SmfNote { p: p as i64, t: t0 as f64 / per, d: tick.saturating_sub(t0).max(1) as f64 / per, v });
                }
            } else if ty == 0xc0 || ty == 0xd0 { o += 1; } else { o += 2; }
        }
        for (k, q) in &open { for (t0, v) in q { notes.push(SmfNote { p: (k % 128) as i64, t: *t0 as f64 / per, d: tick.saturating_sub(*t0).max(1) as f64 / per, v: *v }); } }
        if !notes.is_empty() {
            notes.sort_by(|x, y| x.t.total_cmp(&y.t).then(x.p.cmp(&y.p)));
            parts.push(SmfPart { name, notes });
        }
    }
    if parts.is_empty() { return Err("the MIDI file has no notes".into()); }
    Ok(parts)
}

/// A note as a clip holds it: pitch, start and length in ticks from the clip's start, velocity.
pub type TickNote = (i64, f64, f64, i64);

/// A clip for each part: notes in ticks from the clip's start, the clip covering whole bars. (name, ticks long, notes).
pub fn midi_import_clips(parts: &[SmfPart], bar: f64) -> Vec<(String, f64, Vec<TickNote>)> {
    parts.iter().map(|p| {
        let end = p.notes.iter().map(|n| n.t + n.d).fold(0.0, f64::max) * PPQ;
        let ticks = bar.max((end / bar).ceil() * bar);
        let notes = p.notes.iter().map(|n| (n.p, (n.t * PPQ).round(), (n.d * PPQ).round().max(1.0), n.v)).collect();
        (p.name.clone(), ticks, notes)
    }).collect()
}

/// Where a dropped or imported .mid starts: the bar `tick` is in (main.tsx importAt).
pub fn midi_import_tick(song: &Song, tick: f64) -> f64 {
    song.tempo.as_ref().map_or(tick.max(0.0), |m| m.tick_of_bar((m.bar_at(tick.max(0.0)) + 1e-9).floor()))
}

/// The .mid files among `paths` (by extension).
pub fn is_midi_file(p: &std::path::Path) -> bool {
    p.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("mid") || e.eq_ignore_ascii_case("midi"))
}

impl EditDoc {
    /// Import MIDI: each part as a clip from `tick`, all onto `onto` (a MIDI track) or each on a new MIDI track named
    /// after it. One Undo step. (clip, track) for each.
    pub fn import_midi(&mut self, parts: &[SmfPart], file_name: &str, onto: Option<&str>, tick: f64) -> Vec<(String, String)> {
        let song = self.song();
        let bar = song.tempo.as_ref().map_or(PPQ * 4.0, |m| m.ticks_per_bar_at(tick));
        let clips = midi_import_clips(parts, bar);
        let r = self.ed.tx("Import MIDI", |e| {
            let mut out = vec![];
            let mut after = onto.map(str::to_string).or_else(|| song.tracks.last().map(|t| t.id.clone()));
            for (i, (name, ticks, notes)) in clips.iter().enumerate() {
                let label = if name.is_empty() { if parts.len() > 1 { format!("{file_name} {}", i + 1) } else { file_name.to_string() } } else { name.clone() };
                let track = match onto { Some(t) => t.to_string(), None => { let t = e.add_midi_track(&label, None, after.as_deref()); after = Some(t.clone()); t } };
                if let Some(id) = e.add_midi_clip(&track, tick, *ticks, Some(&label), notes, None, false) { out.push((id, track)); }
            }
            e.commit();
            out
        });
        self.dirty = true;
        r
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use project::edit::clips::NewClip;
    
    fn editor() -> (tempfile::TempDir, EditDoc) {
        let dir = tempfile::tempdir().unwrap();
        let file = crate::fixture::make_project(dir.path(), "ClipEdit").unwrap().togeda;
        (dir, EditDoc::open(&file, "t").unwrap())
    }
    /// Two clips of one sound end to end on a new track: (track, a, b, the join in ticks).
    fn pair(ed: &mut project::edit::Editor) -> (String, String, String, f64) {
        let song = ed.song();
        let src = song.clips.iter().find(|c| c.blob.is_some()).unwrap().clone();
        let track = ed.add_track("Pair", None, None);
        let frames = 48000.0 * 2.0;
        let a = ed.add_clip(NewClip { track: track.clone(), tick: 0.0, blob: src.blob.clone(), frames, name: "A".into(), offset: 48000.0, lane: None, ch: None }, true);
        let song = ed.song();
        let join = length_ticks(&song, song.clips.iter().find(|c| c.id == a).unwrap());
        let b = ed.add_clip(NewClip { track: track.clone(), tick: join, blob: src.blob.clone(), frames, name: "B".into(), offset: 48000.0 * 4.0, lane: None, ch: None }, true);
        (track, a, b, join)
    }

    #[test]
    fn rolling_moves_both_edges_and_stops_at_the_sounds_ends() {
        let (_d, mut d) = editor();
        let ed = &mut d.ed;
        let (_t, a, b, join) = pair(ed);
        let song = ed.song();
        assert_eq!(roll_partner(&song, &b, true), Some(a.clone()));
        assert_eq!(roll_partner(&song, &a, false), Some(b.clone()));
        assert_eq!(roll_partner(&song, &a, true), None, "nothing meets A's start");
        let (sb, sa) = roll_spans(&song, &b, &a, true, join + 480.0).unwrap();
        let (ca, cb) = (song.clips.iter().find(|c| c.id == a).unwrap(), song.clips.iter().find(|c| c.id == b).unwrap());
        // B's start moved later by 480 ticks and A's end with it: A grew, B shrank, the sound under each stayed put.
        assert!((sb.s - (join + 480.0)).abs() < 1.0);
        assert!((edge_of(&song, ca, &sa, false) - (join + 480.0)).abs() < 1.0);
        assert_eq!((sa.o, sa.s), (ca.span.o, ca.span.s));
        assert!(sb.o > cb.span.o && sb.n < cb.span.n);
        // Far past B's end: nothing is left of B, so it doesn't go.
        assert!(roll_spans(&song, &b, &a, true, join * 10.0).is_none());
    }

    #[test]
    fn spot_to_original_time_stamp_puts_stamped_clips_at_their_recorded_time() {
        let (_d, mut d) = editor();
        let ed = &mut d.ed;
        let (_t, a, b, _join) = pair(ed);
        let song = ed.song();
        let blob = song.clips.iter().find(|c| c.id == a).unwrap().blob.clone().unwrap();
        // Recorded at 10:00:00, the project starting at 09:59:58: A (1 s into the file) belongs 3 s in.
        ed.add_file(&blob, "Take", 48000.0 * 60.0, None, true);
        ed.set_file_stamp(&blob, 36000.0, true);
        let song = ed.song();
        let clips: Vec<Clip> = song.clips.iter().filter(|c| c.id == a || c.id == b).map(|c| (**c).clone()).collect();
        let (moves, line) = spot_to_stamp(&song, &clips, 35998.0);
        assert_eq!(moves.len(), 2);
        let map = song.tempo.as_ref().unwrap();
        let ma = moves.iter().find(|m| m.id == a).unwrap();
        assert_eq!(ma.span.s, map.tick_at(3.0 * song.rate).round());
        let mb = moves.iter().find(|m| m.id == b).unwrap();
        assert_eq!(mb.span.s, map.tick_at(6.0 * song.rate).round(), "B is 4 s into the file");
        assert_eq!(line, "Spotted 2 clips to the time they were recorded.");
        // A start after the recording: nothing moves and the line says why.
        let (moves, line) = spot_to_stamp(&song, &clips[..1], 36005.0);
        assert!(moves.is_empty());
        assert!(line.starts_with("1 clip was recorded before the project's start (10:00:05:00)"), "{line}");
        // A clip with no stamp.
        let other: Vec<Clip> = song.clips.iter().filter(|c| c.blob.as_deref() != Some(blob.as_str()) && c.blob.is_some()).take(1).map(|c| (**c).clone()).collect();
        if !other.is_empty() { assert_eq!(spot_to_stamp(&song, &other, 0.0).1, "1 clip has no time stamp."); }
        // The menu item is on when any picked clip has a stamp, not only the clicked one.
        let refs: Vec<&Clip> = clips.iter().chain(&other).collect();
        assert!(any_stamped(&song, &refs));
        assert!(!any_stamped(&song, &other.iter().collect::<Vec<_>>()));
        // A locked clip stays where it is, and the line says so.
        let mut locked = clips.clone();
        locked[0].lock = true;
        assert!(any_stamped(&song, &[&locked[0]]), "a locked stamped clip keeps the item, so the line can say why it stayed");
        let (moves, line) = spot_to_stamp(&song, &locked, 35998.0);
        assert_eq!(moves.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(), [b.as_str()]);
        assert_eq!(line, "Spotted 1 clip to the time it was recorded. 1 locked clip stayed: Lock Clip in the Clip menu unlocks it.");
    }

    #[test]
    fn rolling_is_one_named_undo_step() {
        let (_d, mut d) = editor();
        let (_t, a, b, join) = pair(&mut d.ed);
        assert!(d.roll(&b, true, (join + 480.0) / PPQ));
        let song = d.song();
        assert!((song.clips.iter().find(|c| c.id == b).unwrap().span.s - (join + 480.0)).abs() < 1.0);
        let steps = d.ed.undo_steps().0;
        assert_eq!(steps.last().unwrap().name, "Rolling Edit");
        d.ed.undo();
        let song = d.song();
        assert_eq!(song.clips.iter().find(|c| c.id == b).unwrap().span.s, join);
        assert!(song.clips.iter().any(|c| c.id == a));
    }

    #[test]
    fn the_loop_corner_repeats_the_clip_and_replaces_its_repeats() {
        let (_d, mut d) = editor();
        let ed = &mut d.ed;
        let (track, a, _b, _join) = pair(ed);
        let song = ed.song();
        let ca = song.clips.iter().find(|c| c.id == a).unwrap().clone();
        let len = length_ticks(&song, &ca);
        // The pair's B sits right after A, so loop B's own track's last clip instead: a lone clip on a new track.
        let t2 = ed.add_track("Loop", None, None);
        let id = ed.add_clip(NewClip { track: t2.clone(), tick: 0.0, blob: ca.blob.clone(), frames: ca.span.n, name: "L".into(), offset: ca.span.o, lane: None, ch: None }, true);
        let made = ed.tx("Repeat Clip", |e| e.loop_clip(&id, len * 3.5));
        assert_eq!(made.len(), 3, "two whole repeats and a short one");
        let song = ed.song();
        let on: Vec<&std::sync::Arc<Clip>> = song.clips.iter().filter(|c| c.span.t == t2).collect();
        assert_eq!(on.len(), 4);
        let last = song.clips.iter().find(|c| c.id == made[2]).unwrap();
        assert!(last.span.n < ca.span.n && (last.span.s - len * 3.0).abs() < 2.0);
        assert!(on.iter().filter(|c| c.lg.as_deref() == Some(id.as_str())).count() == 3);
        // Again, shorter: the old repeats go, the new ones come.
        let again = ed.tx("Repeat Clip", |e| e.loop_clip(&id, len * 2.0));
        assert_eq!(again.len(), 1);
        assert_eq!(ed.song().clips.iter().filter(|c| c.span.t == t2).count(), 2);
        let _ = track;
    }

    #[test]
    fn repeat_places_cut_the_last_short() {
        assert_eq!(repeat_places(0.0, 4.0, 4.0), vec![]);
        assert_eq!(repeat_places(0.0, 4.0, 10.0), vec![(4.0, 4.0), (8.0, 2.0)]);
        assert_eq!(repeat_end(0.0, 4.0, -2.0, None), 4.0);
        assert_eq!(repeat_end(0.0, 4.0, 3.9, Some(1.0)), 8.0);
    }

    #[test]
    fn a_range_moves_to_the_track_above_or_below() {
        let rows: Vec<String> = ["a", "b", "c"].iter().map(|s| s.to_string()).collect();
        let r = TimeRange { s: 0.0, e: 960.0, tracks: vec!["a".into(), "b".into()] };
        assert_eq!(shift_range(&r, &rows, 1).unwrap().tracks, vec!["b".to_string(), "c".into()]);
        assert!(shift_range(&r, &rows, -1).is_none());
        assert!(shift_range(&shift_range(&r, &rows, 1).unwrap(), &rows, 1).is_none());
        assert_eq!(grow_range(&r, &rows, 1).unwrap().tracks, rows);
        assert!(grow_range(&r, &rows, -1).is_none());
        let i = Insert { tick: 480.0, track: "b".into() };
        assert_eq!(shift_insert(&i, &rows, -1).unwrap().track, "a");
        assert!(shift_insert(&Insert { tick: 0.0, track: "c".into() }, &rows, 1).is_none());
    }

    #[test]
    fn hits_are_the_next_stop_either_way_and_select_to_grows_the_time() {
        let stops = [0.0, 480.0, 960.0, 1920.0];
        assert_eq!(next_stop(&stops, 480.0, 1), Some(960.0));
        assert_eq!(next_stop(&stops, 480.0, -1), Some(0.0));
        assert_eq!(next_stop(&stops, 1920.0, 1), None);
        let tracks = vec!["a".to_string()];
        let r = extend_to(None, &tracks, 480.0, 960.0, 1);
        assert_eq!((r.s, r.e), (480.0, 960.0));
        let r2 = extend_to(Some(&r), &tracks, hit_from(Some(&r), true, 0.0, 1), 1920.0, 1);
        assert_eq!((r2.s, r2.e), (480.0, 1920.0));
        let r3 = extend_to(Some(&r2), &tracks, hit_from(Some(&r2), true, 0.0, -1), 0.0, -1);
        assert_eq!((r3.s, r3.e), (0.0, 1920.0));
    }

    #[test]
    fn hit_stops_wait_for_a_files_hits_and_find_those_inside_the_clip() {
        let (_d, d) = editor();
        let song = d.song();
        let c = song.clips.iter().find(|c| c.blob.is_some() && c.lane.is_none()).unwrap();
        let tracks = vec![c.span.t.clone()];
        assert_eq!(hit_stops(&song, &tracks, |_| None).unwrap_err(), c.name);
        let at = c.span.o + c.span.n * 0.5;
        let hits = [at];
        let got = hit_stops(&song, &tracks, |_| Some(&hits[..])).unwrap();
        assert!(got.iter().any(|t| *t > c.span.s && *t < c.span.s + length_ticks(&song, c)), "a stop inside the clip");
        assert!(got.contains(&c.span.s.round()));
    }

    #[test]
    fn spot_reads_positions_and_times_and_moves_the_first_clip_there() {
        let (_d, d) = editor();
        let song = d.song();
        let bar3 = parse_spot_start(&song, "3").unwrap();
        assert_eq!(bar3, song.tempo.as_ref().unwrap().tick_of_bar(2.0));
        let t = parse_spot_start(&song, "0:02").unwrap();
        assert!((t - song.tempo.as_ref().unwrap().tick_at(2.0 * song.rate)).abs() < 2.0);
        assert!(parse_spot_start(&song, "nonsense").is_none());
        assert_eq!(spot_shift(&[960.0, 1920.0], 480.0), -480.0);
        assert_eq!(spot_shift(&[], 480.0), 0.0);
    }

    #[test]
    fn insert_midi_clip_covers_the_time_or_a_bar_and_only_on_midi_tracks() {
        let (_d, mut d) = editor();
        let ed = &mut d.ed;
        let midi = ed.add_midi_track("Keys", None, None);
        ed.commit();
        let song = ed.song();
        let audio = song.tracks.iter().find(|t| !t.midi).unwrap().id.clone();
        let r = TimeRange { s: 0.0, e: 1920.0, tracks: vec![midi.clone(), audio.clone()] };
        assert_eq!(midi_clip_places(&song, Some(&r), None, None, 0.0), vec![(midi.clone(), 0.0, 1920.0)]);
        let i = Insert { tick: 3840.0, track: midi.clone() };
        assert_eq!(midi_clip_places(&song, None, Some(&i), None, 0.0), vec![(midi.clone(), 3840.0, 3840.0 + PPQ * 4.0)]);
        assert_eq!(midi_clip_places(&song, None, None, Some(&audio), 0.0), vec![]);
        assert_eq!(midi_clip_places(&song, None, None, Some(&midi), 960.0)[0].1, 960.0);
    }

    /// A one-track .mid: a quarter-note C3 then E3 at 480 per beat, named "Lead".
    fn smf() -> Vec<u8> {
        let mut t = vec![0, 0xff, 0x03, 4, b'L', b'e', b'a', b'd'];
        t.extend([0, 0x90, 60, 100, 0x83, 0x60, 0x80, 60, 0]); // 480 ticks later off (vlq 0x83 0x60 = 480)
        t.extend([0, 0x90, 64, 90, 0x83, 0x60, 0x80, 64, 0, 0, 0xff, 0x2f, 0]);
        let mut b = b"MThd".to_vec();
        b.extend([0, 0, 0, 6, 0, 0, 0, 1, 0x01, 0xe0]);
        b.extend(b"MTrk");
        b.extend((t.len() as u32).to_be_bytes());
        b.extend(t);
        b
    }

    /// A .mid with one track holding `t`, its chunk length as given.
    fn smf_of(t: &[u8], len: u32) -> Vec<u8> {
        let mut b = b"MThd".to_vec();
        b.extend([0, 0, 0, 6, 0, 0, 0, 1, 0x01, 0xe0]);
        b.extend(b"MTrk");
        b.extend(len.to_be_bytes());
        b.extend(t);
        b
    }

    #[test]
    fn damaged_and_empty_mid_files_say_so_and_never_crash() {
        // Only meta events (a tempo, a name, the end): no notes.
        let meta = [0, 0xff, 0x51, 3, 7, 0xa1, 0x20, 0, 0xff, 0x03, 2, b'X', b'Y', 0, 0xff, 0x2f, 0];
        assert_eq!(read_smf(&smf_of(&meta, meta.len() as u32)), Err("the MIDI file has no notes".to_string()));
        // A meta event whose length runs to the end of memory (an endless run of 0xff length bytes).
        let mut huge = vec![0, 0xff, 0x03];
        huge.extend([0xff; 12]);
        huge.push(0x7f);
        assert!(read_smf(&smf_of(&huge, huge.len() as u32)).is_err());
        // A delta time that overflows, then notes: no panic.
        let mut wrap = vec![];
        for _ in 0..3 { wrap.extend([0xff; 10]); wrap.extend([0x7f, 0x90, 60, 100]); }
        wrap.extend([0x00, 0x80, 60, 0]);
        let _ = read_smf(&smf_of(&wrap, wrap.len() as u32));
        // A chunk that says it is longer than the file, cut off mid-note, and a sysex past the end.
        let cut = [0, 0x90, 60, 100, 0x83];
        let _ = read_smf(&smf_of(&cut, u32::MAX));
        let sysex = [0, 0xf0, 0xff, 0xff, 0xff, 0x7f, 1, 2];
        assert!(read_smf(&smf_of(&sysex, sysex.len() as u32)).is_err());
        // A header alone, or junk.
        assert!(read_smf(b"MThd\0\0\0\x06\0\0\0\x01\x01\xe0").is_err());
        assert!(read_smf(b"RIFF....").is_err());
    }

    #[test]
    fn a_mid_file_reads_and_lands_as_a_clip_on_a_new_or_given_midi_track() {
        let parts = read_smf(&smf()).unwrap();
        assert_eq!(parts.len(), 1);
        assert_eq!(parts[0].name, "Lead");
        assert_eq!(parts[0].notes, vec![SmfNote { p: 60, t: 0.0, d: 1.0, v: 100 }, SmfNote { p: 64, t: 1.0, d: 1.0, v: 90 }]);
        assert!(read_smf(&[1, 2, 3]).is_err());
        let clips = midi_import_clips(&parts, PPQ * 4.0);
        assert_eq!(clips[0].1, PPQ * 4.0, "one whole bar");
        assert_eq!(clips[0].2[1], (64, PPQ, PPQ, 90));
        let (_d, mut d) = editor();
        let made = d.import_midi(&parts, "song", None, 3840.0);
        assert_eq!(made.len(), 1);
        let song = d.song();
        let t = song.tracks.iter().find(|t| t.id == made[0].1).unwrap();
        assert!(t.midi && t.name == "Lead");
        assert_eq!(song.clips.iter().find(|c| c.id == made[0].0).unwrap().notes.as_ref().unwrap().len(), 2);
        assert_eq!(d.ed.undo_steps().0.last().unwrap().name, "Import MIDI");
        let onto = d.import_midi(&parts, "song", Some(&made[0].1), 7680.0);
        assert_eq!(onto[0].1, made[0].1);
    }
}
