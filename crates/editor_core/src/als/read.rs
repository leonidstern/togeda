//! Reads a Live Set's XML into the DAWproject import's plan (Leo 2026-12-09, "do 1-9"). Our own reader, written from the
//! files themselves (GPL readers were only looked at): Live 10, 11 and 12. Times in a Live Set are beats on the
//! arrangement; a clip's own content is in beats when it's warped and in seconds when it isn't, so every clip is laid
//! out in absolute seconds through the set's tempo map, as the plan wants. Looped clips are written out one pass at a
//! time. What Togeda can't play (Live's own instruments and effects, VST2, Drum Racks) goes in the report, with the
//! advice to freeze those tracks in Live first: a frozen track plays its freeze audio.
use super::find::Finder;
use super::standins;
use crate::dawproject::read::{PlanLoop, Plan, PlanAuto, PlanClip, PlanFx, PlanMidi, PlanNote, PlanSend, PlanSlot, PlanTrack, Tempo, MAX_RETURNS};
use base64::Engine as _;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use project::edit::notes::NOTES_PER_CLIP_MAX;

pub(crate) type N<'a, 'i> = roxmltree::Node<'a, 'i>;

pub(crate) fn kid<'a, 'i>(n: N<'a, 'i>, name: &str) -> Option<N<'a, 'i>> { n.children().find(|c| c.is_element() && c.tag_name().name() == name) }
pub(crate) fn at<'a, 'i>(n: N<'a, 'i>, path: &str) -> Option<N<'a, 'i>> { path.split('/').try_fold(n, kid) }
pub(crate) fn kids<'a, 'i>(n: N<'a, 'i>) -> impl Iterator<Item = N<'a, 'i>> { n.children().filter(|c| c.is_element()) }
pub(crate) fn val<'a>(n: N<'a, '_>, path: &str) -> Option<&'a str> { at(n, path)?.attribute("Value") }
pub(crate) fn num(n: N, path: &str) -> Option<f64> { val(n, path)?.trim().parse::<f64>().ok().filter(|x| x.is_finite()) }
pub(crate) fn flag(n: N, path: &str) -> Option<bool> { match val(n, path)? { "true" => Some(true), "false" => Some(false), _ => None } }
fn anum(n: N, k: &str) -> Option<f64> { n.attribute(k)?.trim().parse::<f64>().ok().filter(|x| x.is_finite()) }
fn tag<'a>(n: &N<'a, '_>) -> &'a str { n.tag_name().name() }
pub(crate) fn target_id(n: N, path: &str) -> Option<String> { at(n, path)?.attribute("Id").map(str::to_string) }

/// Live's 70 clip and track colors, by index.
const LIVE_COLORS: [u32; 70] = [
    0xFF94A6, 0xFFA529, 0xCC9927, 0xF7F47C, 0xBFFB00, 0x1AFF2F, 0x25FFA8, 0x5CFFE8, 0x8BC5FF, 0x5480E4, 0x92A7FF, 0xD86CE4, 0xE553A0, 0xFFFFFF,
    0xFF3636, 0xF66C03, 0x99724B, 0xFFF034, 0x87FF67, 0x3DC300, 0x00BFAF, 0x19E9FF, 0x10A4EE, 0x007DC0, 0x886CE4, 0xB677C6, 0xFF39D4, 0xD0D0D0,
    0xE2675A, 0xFFA374, 0xD3AD71, 0xEDFFAE, 0xD2E498, 0xBAD074, 0x9BC48D, 0xD4FDE1, 0xCDF1F8, 0xB9C1E3, 0xCDBBE4, 0xAE98E5, 0xE5DCE1, 0xA9A9A9,
    0xC6928B, 0xB78256, 0x99836A, 0xBFBA69, 0xA6BE00, 0x7DB04D, 0x88C2BA, 0x9BB3C4, 0x85A5C2, 0x8393CC, 0xA595B5, 0xBF9FBE, 0xBC7196, 0x7B7B7B,
    0xAF3333, 0xA95131, 0x724F41, 0xDBC300, 0x85961F, 0x539F31, 0x0A9C8E, 0x236384, 0x1A2F96, 0x2F52A2, 0x624BAD, 0xA34BAD, 0xCC2E6E, 0x3C3C3C,
];
pub(crate) fn color_hex(i: Option<f64>) -> Option<String> {
    let i = i? as i64;
    (0..70).contains(&i).then(|| format!("#{:06x}", LIVE_COLORS[i as usize]))
}

/// A linear gain as dB (silence is −200).
pub(crate) fn gain_db(g: f64) -> f64 { if g <= 0.0 { -200.0 } else { (20.0 * g.log10()).clamp(-200.0, 24.0) } }
/// Live's time signature parameter: numerator − 1 plus 99 times the denominator's power of two.
fn sig_of(v: f64) -> (u32, u32) {
    let v = v.max(0.0) as u32;
    ((v % 99 + 1).clamp(1, 99), 1u32 << (v / 99).min(5))
}
/// Live's first automation point sits at this time, the value before any other point.
const BEFORE: f64 = -63_072_000.0;
const MAX_POINTS: usize = 10_000;
const MAX_PASSES: usize = 512;
const MAX_NOTES: usize = 200_000;
const MAX_SCENES: usize = 256;

/// An automation lane's points as Live keeps them: (beat, value, step to the next).
type Events = Vec<(f64, f64, bool)>;
fn events(auto: Option<N>) -> Events {
    let mut out: Events = vec![];
    for e in auto.and_then(|a| at(a, "Events")).map(|e| kids(e).collect::<Vec<_>>()).unwrap_or_default() {
        let Some(t) = anum(e, "Time") else { continue };
        let v = match e.attribute("Value") { Some("true") => 1.0, Some("false") => 0.0, Some(s) => match s.trim().parse::<f64>() { Ok(x) if x.is_finite() => x, _ => continue }, None => continue };
        out.push((if t <= BEFORE + 1.0 { f64::NEG_INFINITY } else { t }, v, tag(&e) != "FloatEvent"));
    }
    out.sort_by(|a, b| a.0.total_cmp(&b.0));
    out
}
/// A track's lanes by the parameter they move (its automation target's id).
fn envelopes(track: N) -> HashMap<String, Events> {
    let mut m = HashMap::new();
    for env in at(track, "AutomationEnvelopes/Envelopes").into_iter().flat_map(kids) {
        let (Some(id), auto) = (val(env, "EnvelopeTarget/PointeeId"), kid(env, "Automation")) else { continue };
        let ev = events(auto);
        if !ev.is_empty() { m.insert(id.to_string(), ev); }
    }
    m
}

/// What an automation target moves.
#[derive(Clone)]
enum Target { Vol, Pan, Fx { key: String, param: String, conv: standins::Conv }, Skip(&'static str) }

/// Where one clip's content plays: content [c0, c1) at arrangement beat `a`.
#[derive(Clone, Copy, Debug)]
struct Piece { c0: f64, c1: f64, a: f64 }
/// A clip's passes: from its start marker to the loop's end, then the loop again until the clip ends.
fn passes(start: f64, len: f64, ls: f64, le: f64, first: f64, looped: bool) -> Vec<Piece> {
    if len <= 0.0 { return vec![]; }
    if !looped || le - ls <= 1e-9 { return vec![Piece { c0: first, c1: first + len, a: start }]; }
    let mut out = vec![];
    let (mut c, mut done) = (first.min(le - 1e-9), 0.0);
    while done < len - 1e-9 && out.len() < MAX_PASSES {
        let n = (le - c).min(len - done);
        if n <= 1e-9 { c = ls; continue; }
        out.push(Piece { c0: c, c1: c + n, a: start + done });
        done += n;
        c = ls;
    }
    out
}

/// A warped clip's beats to its file's seconds through its warp markers, past the ends along the nearest stretch.
struct Warp { m: Vec<(f64, f64)>, spb: f64 }
impl Warp {
    fn of(clip: N, bpm: f64) -> Warp {
        let mut m: Vec<(f64, f64)> = at(clip, "WarpMarkers").into_iter().flat_map(kids)
            .filter_map(|w| Some((anum(w, "BeatTime")?, anum(w, "SecTime")?))).collect();
        m.sort_by(|a, b| a.0.total_cmp(&b.0));
        m.dedup_by(|b, a| (b.0 - a.0).abs() < 1e-9);
        Warp { m, spb: 60.0 / bpm.max(1.0) }
    }
    fn sec(&self, b: f64) -> f64 {
        let m = &self.m;
        match m.len() {
            0 => b * self.spb,
            1 => m[0].1 + (b - m[0].0) * self.spb,
            n => {
                let i = m.partition_point(|p| p.0 <= b).clamp(1, n - 1);
                let (p, q) = (m[i - 1], m[i]);
                p.1 + (b - p.0) * (q.1 - p.1) / (q.0 - p.0)
            }
        }
    }
    fn inside(&self, c0: f64, c1: f64) -> impl Iterator<Item = f64> + '_ { self.m.iter().map(|p| p.0).filter(move |b| *b > c0 + 1e-9 && *b < c1 - 1e-9) }
}

fn warp_mode(v: Option<f64>) -> &'static str { match v.unwrap_or(0.0) as i64 { 0 => "beats", 3 => "repitch", _ => "complex" } }

/// One note list of a MIDI clip in content beats.
fn clip_notes(clip: N) -> Vec<PlanNote> {
    let mut out = vec![];
    for kt in at(clip, "Notes/KeyTracks").into_iter().flat_map(kids) {
        let Some(p) = num(kt, "MidiKey") else { continue };
        for e in at(kt, "Notes").into_iter().flat_map(kids) {
            if e.attribute("IsEnabled") == Some("false") { continue; }
            let (Some(t), Some(d)) = (anum(e, "Time"), anum(e, "Duration")) else { continue };
            let c = anum(e, "Probability").filter(|c| *c < 1.0).map(|c| c.clamp(0.0, 1.0));
            out.push(PlanNote { p: p.round().clamp(0.0, 127.0) as i64, t, d: d.max(0.0), v: anum(e, "Velocity").unwrap_or(100.0).round().clamp(1.0, 127.0) as i64, c });
            if out.len() >= MAX_NOTES { return out; }
        }
    }
    out
}
/// The notes that start inside the pieces, moved to beats from the clip's start and cut at their piece's end.
/// At most a clip's worth of notes (`NOTES_PER_CLIP_MAX`, the earliest passes first); the rest only counted in `left`.
fn notes_in(notes: &[PlanNote], pieces: &[Piece], start: f64, left: &mut usize) -> Vec<PlanNote> {
    let mut out = vec![];
    for pc in pieces {
        for n in notes.iter().filter(|n| n.t >= pc.c0 - 1e-9 && n.t < pc.c1 - 1e-9) {
            if out.len() >= NOTES_PER_CLIP_MAX { *left += 1; continue; }
            out.push(PlanNote { t: n.t - pc.c0 + pc.a - start, d: n.d.min(pc.c1 - n.t), ..n.clone() });
        }
    }
    out.sort_by(|a, b| a.t.total_cmp(&b.t).then(a.p.cmp(&b.p)));
    out
}

/// The reading itself: what goes into the plan and what goes into the report on the way.
struct Reader<'f> {
    tempo: Tempo, bpm: f64, finder: &'f mut Finder,
    changed: Vec<String>, skipped: Vec<String>,
    /// Live's own devices left out, per track; parameters' automation that has no lane here.
    live: Vec<(String, Vec<String>)>, stands: Vec<(String, String)>, utility: usize, auto_left: BTreeSet<&'static str>, clip_auto: usize, cc_lanes: usize, transposed: usize, notes_left: usize,
    key_n: usize, stamp: u64,
}

impl<'f> Reader<'f> {
    fn sec(&self, beat: f64) -> f64 { self.tempo.sec(beat) }
    /// Session View clips play at the project's first tempo, whatever the arrangement's tempo does.
    fn slot_sec(&self, beats: f64) -> f64 { beats * 60.0 / self.bpm }
    fn new_key(&mut self) -> String { self.key_n += 1; format!("als{:x}{:x}", self.stamp, self.key_n) }

    /// The sample a clip plays: its path when found on this Mac, else "?/<name>".
    fn file_of(&mut self, clip: N) -> String {
        match at(clip, "SampleRef/FileRef") {
            Some(f) => self.finder.locate(f),
            None => "?/(no file)".into(),
        }
    }

    /// An audio clip as plan clips, one per pass, at arrangement beat `start` (Session View clips: 0) for `len` beats.
    fn audio(&mut self, clip: N, start: f64, len: f64, session: bool) -> (Vec<PlanClip>, bool, f64) {
        let (ls, le) = (num(clip, "Loop/LoopStart").unwrap_or(0.0), num(clip, "Loop/LoopEnd").unwrap_or(0.0));
        let looped = flag(clip, "Loop/LoopOn").unwrap_or(false);
        let first = ls + num(clip, "Loop/StartRelative").unwrap_or(0.0);
        let warped = flag(clip, "IsWarped").unwrap_or(true);
        let file = self.file_of(clip);
        let name = val(clip, "Name").unwrap_or("").chars().take(64).collect::<String>();
        let gain_db = gain_db(num(clip, "SampleVolume").unwrap_or(1.0)).max(-96.0);
        let mute = flag(clip, "Disabled").unwrap_or(false);
        let transpose = num(clip, "PitchCoarse").unwrap_or(0.0) + num(clip, "PitchFine").unwrap_or(0.0) / 100.0;
        // Warp keeps a transposition; an unwarped clip Live sped up or down plays at its own speed here.
        if transpose != 0.0 && !warped { self.transposed += 1; }
        let declared = match (num(clip, "SampleRef/DefaultDuration"), num(clip, "SampleRef/DefaultSampleRate")) { (Some(n), Some(r)) if r > 0.0 => Some(n / r), _ => None };
        let (fi, fo) = (num(clip, "Fades/FadeInLength").unwrap_or(0.0).max(0.0), num(clip, "Fades/FadeOutLength").unwrap_or(0.0).max(0.0));
        // Session View clips play their loop (or from the start marker to the end) once and loop if asked.
        let (pieces, slot_len) = if session {
            let (c0, c1) = if looped { (ls, le) } else { (first, le) };
            (vec![Piece { c0, c1, a: 0.0 }], (c1 - c0).max(0.0))
        } else if warped {
            (passes(start, len, ls, le, first, looped), len)
        } else {
            // Not warped: the content is in seconds, so the passes are laid out in seconds.
            let secs = self.sec(start + len) - self.sec(start);
            (passes(0.0, secs, ls, le, first, looped), secs)
        };
        let warp = Warp::of(clip, self.bpm);
        let mode = warp_mode(num(clip, "WarpMode"));
        // A looping clip on the arrangement stays one clip that loops (Live's Loop is the clip's loop here too).
        if !session && looped && le - ls > 1e-9 && !pieces.is_empty() {
            let mut c = PlanClip { file, name, gain_db, mute, declared, mode, transpose: if warped { transpose } else { 0.0 }, ..Default::default() };
            let last = &pieces[pieces.len() - 1];
            if warped {
                let lo = first.min(ls);
                let mut marks = vec![(0.0, warp.sec(lo))];
                for b in warp.inside(lo, le) { marks.push((b - lo, warp.sec(b))); }
                marks.push((le - lo, warp.sec(le)));
                let played: f64 = pieces.iter().map(|p| warp.sec(p.c1) - warp.sec(p.c0)).sum();
                c.lp = Some(PlanLoop { marks, a: warp.sec(ls), len: warp.sec(le) - warp.sec(ls), played });
                c.start = self.sec(start);
                c.length = self.sec(start + len) - c.start;
                c.offset = warp.sec(pieces[0].c0);
                if fi > 0.0 { c.fade_in = warp.sec((pieces[0].c0 + fi).min(pieces[0].c1)) - c.offset; }
                if fo > 0.0 { c.fade_out = warp.sec(last.c1) - warp.sec((last.c1 - fo).max(last.c0)); }
            } else {
                c.lp = Some(PlanLoop { marks: vec![], a: ls, len: le - ls, played: pieces.iter().map(|p| p.c1 - p.c0).sum() });
                c.start = self.sec(start);
                c.length = slot_len;
                c.offset = pieces[0].c0;
                if fi > 0.0 { c.fade_in = (self.sec(start + fi) - self.sec(start)).min(c.length); }
                if fo > 0.0 { c.fade_out = (self.sec(start + len) - self.sec((start + len - fo).max(start))).min(c.length); }
            }
            return (vec![c], looped, slot_len);
        }
        let n = pieces.len();
        let mut out = vec![];
        for (i, pc) in pieces.iter().enumerate() {
            let mut c = PlanClip { file: file.clone(), name: name.clone(), gain_db, mute, declared, mode, transpose: if warped { transpose } else { 0.0 }, ..Default::default() };
            if warped {
                let (a0, a1) = (pc.a + if session { 0.0 } else { 0.0 }, pc.a + pc.c1 - pc.c0);
                let base = if session { 0.0 } else { start };
                let at_beat = |b: f64| if session { b - pc.c0 } else { a0 + (b - pc.c0) };
                c.start = if session { 0.0 } else { self.sec(a0) };
                c.length = if session { self.slot_sec(pc.c1 - pc.c0) } else { self.sec(a1) - c.start };
                c.offset = warp.sec(pc.c0);
                let mut pts: Vec<(f64, f64)> = vec![(0.0, warp.sec(pc.c0))];
                for b in warp.inside(pc.c0, pc.c1) {
                    let t = if session { self.slot_sec(at_beat(b)) } else { self.sec(at_beat(b)) - c.start };
                    pts.push((t, warp.sec(b)));
                }
                pts.push((c.length, warp.sec(pc.c1)));
                c.warp = Some(pts);
                // Fades are in beats on the arrangement.
                if i == 0 && fi > 0.0 { c.fade_in = (self.sec(base + fi.min(len)) - self.sec(base)).min(c.length); }
                if i + 1 == n && fo > 0.0 { c.fade_out = (self.sec(a1) - self.sec((a1 - fo).max(a0))).min(c.length); }
            } else {
                let s0 = if session { 0.0 } else { self.sec(start) };
                c.start = s0 + pc.a;
                c.length = pc.c1 - pc.c0;
                c.offset = pc.c0;
                if i == 0 && fi > 0.0 { c.fade_in = (self.sec(start + fi) - self.sec(start)).min(c.length); }
                if i + 1 == n && fo > 0.0 { c.fade_out = (self.sec(start + len) - self.sec((start + len - fo).max(start))).min(c.length); }
            }
            if c.length > 1e-6 { out.push(c); }
        }
        (out, looped, if session && warped { self.slot_sec(slot_len) } else { slot_len })
    }

    /// A MIDI clip on the arrangement at `start` for `len` beats, its loops written out.
    fn midi(&mut self, clip: N, start: f64, len: f64) -> PlanMidi {
        let (ls, le) = (num(clip, "Loop/LoopStart").unwrap_or(0.0), num(clip, "Loop/LoopEnd").unwrap_or(0.0));
        let looped = flag(clip, "Loop/LoopOn").unwrap_or(false);
        let first = ls + num(clip, "Loop/StartRelative").unwrap_or(0.0);
        let pieces = passes(start, len, ls, le, first, looped);
        let played: f64 = pieces.iter().map(|p| p.c1 - p.c0).sum();
        if played < len - 1e-6 {
            self.changed.push(format!("A MIDI clip at bar {} loops more than {MAX_PASSES} times: its notes stop after that.", (start / 4.0).floor() as i64 + 1));
        }
        self.count_cc(clip);
        PlanMidi { name: val(clip, "Name").unwrap_or("").chars().take(64).collect(), start: self.sec(start), beats: len, notes: notes_in(&clip_notes(clip), &pieces, start, &mut self.notes_left),
            lane: None, mute: flag(clip, "Disabled").unwrap_or(false) }
    }
    fn count_cc(&mut self, clip: N) { self.cc_lanes += at(clip, "Envelopes/Envelopes").into_iter().flat_map(kids).count(); }

    /// Every arrangement clip under `events` (audio and MIDI).
    fn arrangement(&mut self, events: Option<N>, t: &mut PlanTrack, lane: Option<usize>, targets: &HashMap<String, Target>, vol_mod: Option<&str>) {
        for c in events.into_iter().flat_map(kids) {
            let Some(start) = anum(c, "Time") else { continue };
            let end = num(c, "CurrentEnd").unwrap_or(start);
            let len = end - num(c, "CurrentStart").unwrap_or(start);
            if len <= 0.0 { continue; }
            match tag(&c) {
                "AudioClip" => {
                    let (mut cs, _, _) = self.audio(c, start, len, false);
                    self.clip_envelopes(c, start, len, &mut cs, t, targets, vol_mod);
                    for mut x in cs { x.lane = lane; t.clips.push(x); }
                }
                "MidiClip" => { let mut m = self.midi(c, start, len); m.lane = lane; t.midi_clips.push(m); }
                _ => {}
            }
        }
    }

    /// Pick 8: a clip's envelopes. Its volume (Live's clip modulation of the track's volume) becomes the clip's gain
    /// line; one on a parameter with a lane here moves that lane over the clip's time; others are counted.
    #[allow(clippy::too_many_arguments)]
    fn clip_envelopes(&mut self, clip: N, start: f64, len: f64, cs: &mut [PlanClip], t: &mut PlanTrack, targets: &HashMap<String, Target>, vol_mod: Option<&str>) {
        let (ls, le) = (num(clip, "Loop/LoopStart").unwrap_or(0.0), num(clip, "Loop/LoopEnd").unwrap_or(0.0));
        let first = ls + num(clip, "Loop/StartRelative").unwrap_or(0.0);
        let looped = flag(clip, "Loop/LoopOn").unwrap_or(false);
        let warped = flag(clip, "IsWarped").unwrap_or(true);
        for env in at(clip, "Envelopes/Envelopes").into_iter().flat_map(kids) {
            let Some(id) = val(env, "EnvelopeTarget/PointeeId") else { continue };
            let ev: Events = events(kid(env, "Automation")).into_iter().map(|e| (e.0.max(0.0), e.1, e.2)).collect();
            if ev.is_empty() { continue; }
            if Some(id) == vol_mod && warped {
                // Content beats to source seconds, per pass.
                let w = Warp::of(clip, self.bpm);
                for c in cs.iter_mut() { c.gp = ev.iter().map(|e| (w.sec(e.0), gain_db(e.1).max(-96.0))).collect(); }
                continue;
            }
            let Some(Target::Fx { .. } | Target::Vol | Target::Pan) = targets.get(id) else { self.clip_auto += 1; continue };
            // Content beats to arrangement beats through the passes (warped clips; others keep their beats as they are).
            let pieces = if warped { passes(start, len, ls, le, first, looped) } else { vec![Piece { c0: 0.0, c1: len, a: start }] };
            let mut pts: Events = vec![];
            for pc in &pieces {
                for e in ev.iter().filter(|e| e.0 >= pc.c0 && e.0 < pc.c1) { pts.push((pc.a + e.0 - pc.c0, e.1, e.2)); }
            }
            if let Some(a) = self.lane(&targets[id], &pts) { merge_lane(&mut t.auto, a, self.sec(start), self.sec(start + len)); }
            self.changed_once("Clip envelopes on plug-in parameters, volume and pan became the track's automation over each clip.");
        }
    }

    fn changed_once(&mut self, s: &str) { if !self.changed.iter().any(|c| c == s) { self.changed.push(s.into()); } }

    /// A lane from Live's points in arrangement beats.
    fn lane(&mut self, tg: &Target, ev: &Events) -> Option<PlanAuto> {
        let mut pts: Vec<(f64, f64, bool)> = vec![];
        for (i, e) in ev.iter().enumerate() {
            // The value before the first point only counts when nothing else is at the start.
            let beat = if e.0.is_infinite() { if ev.get(i + 1).is_some_and(|n| n.0 <= 0.0) { continue } else { 0.0 } } else { e.0.max(0.0) };
            let v = match tg {
                Target::Vol => gain_db(e.1),
                Target::Pan => e.1.clamp(-1.0, 1.0),
                Target::Fx { conv, .. } => conv(e.1).clamp(0.0, 1.0),
                Target::Skip(w) => { self.auto_left.insert(w); return None; }
            };
            pts.push((self.sec(beat), v, e.2));
            if pts.len() >= MAX_POINTS { break; }
        }
        if pts.is_empty() { return None; }
        let (target, name) = match tg { Target::Vol => ("vol".to_string(), "Volume".to_string()), Target::Pan => ("pan".into(), "Pan".into()), Target::Fx { key, param, .. } => (format!("fx:{key}:{param}"), param.clone()), Target::Skip(_) => unreachable!() };
        Some(PlanAuto { target, name, points: pts })
    }

    /// A chain of devices: plug-ins with their settings, racks, stand-ins for a few of Live's devices. Live's other
    /// devices are named in `left`.
    #[allow(clippy::too_many_arguments)]
    fn chain(&mut self, devs: Option<N>, track: &str, fx: &mut Vec<PlanFx>, racks: &mut Vec<(String, Vec<String>)>, targets: &mut HashMap<String, Target>,
        left: &mut Vec<String>, mix: &mut (f64, f64, bool), in_rack: bool) {
        let list: Vec<N> = devs.into_iter().flat_map(kids).collect();
        self.chain_list(&list, track, fx, racks, targets, left, mix, in_rack);
    }

    /// [`Self::chain`] over a list of devices.
    #[allow(clippy::too_many_arguments)]
    fn chain_list(&mut self, devs: &[N], track: &str, fx: &mut Vec<PlanFx>, racks: &mut Vec<(String, Vec<String>)>, targets: &mut HashMap<String, Target>,
        left: &mut Vec<String>, mix: &mut (f64, f64, bool), in_rack: bool) {
        for d in devs.iter().copied() {
            let t = tag(&d);
            let user = val(d, "UserName").filter(|s| !s.trim().is_empty()).map(str::to_string);
            let off = flag(d, "On/Manual") == Some(false);
            match t {
                "PluginDevice" | "AuPluginDevice" | "Vst3PluginDevice" => {
                    if let Some(f) = self.plugin(d, track, off, targets) { fx.push(f); } else if let Some(n) = plugin_name(d) { left.push(n); }
                }
                "AudioEffectGroupDevice" | "InstrumentGroupDevice" | "MidiEffectGroupDevice" => {
                    let used = used_branches(d);
                    let rack_name = user.clone().unwrap_or_else(|| match t { "InstrumentGroupDevice" => "Instrument Rack", "MidiEffectGroupDevice" => "MIDI Effect Rack", _ => "Audio Effect Rack" }.to_string());
                    if used.len() > 1 { self.changed.push(format!("{track}: {rack_name} has {} chains side by side; only its first plays here.", used.len())); }
                    let before = fx.len();
                    if let Some(b) = used.first() { self.chain(rack_chain(*b), track, fx, racks, targets, left, mix, true); }
                    // A rack that's off turns off what's in it.
                    if off { for f in fx[before..].iter_mut() { f.bypass = true; } }
                    let keys: Vec<String> = fx[before..].iter().map(|f| f.key.clone()).collect();
                    // A rack inside a rack joins the outer one; macros aren't mapped.
                    if !in_rack && !keys.is_empty() { racks.retain(|(_, k)| !k.iter().any(|x| keys.contains(x))); racks.push((rack_name, keys)); }
                }
                _ => {
                    let live = standins::live_name(t);
                    match standins::stand_in(d, t, self.bpm) {
                        Some(standins::Stand::Fx(mut f, params)) => {
                            f.key = self.new_key(); f.bypass = off;
                            for (id, (pid, conv)) in params { targets.insert(id, Target::Fx { key: f.key.clone(), param: pid, conv }); }
                            self.stands.push((live.clone(), f.name.clone()));
                            fx.push(f);
                        }
                        Some(standins::Stand::Utility { db, pan, mute }) => {
                            if !off { mix.0 += db; mix.1 = (mix.1 + pan).clamp(-1.0, 1.0); mix.2 |= mute; }
                            self.utility += 1;
                        }
                        None => left.push(live),
                    }
                }
            }
        }
    }

    /// A VST3 or AU plug-in with its settings (or, without them, its parameters).
    fn plugin(&mut self, d: N, track: &str, off: bool, targets: &mut HashMap<String, Target>) -> Option<PlanFx> {
        let desc = at(d, "PluginDesc").and_then(|p| kids(p).next())?;
        let name: String = val(desc, "Name").or(val(desc, "PlugName")).unwrap_or("Plug-in").chars().take(64).collect();
        let key = self.new_key();
        let (plugin, format, state, inst): (String, &str, Option<Vec<u8>>, bool) = match tag(&desc) {
            "Vst3PluginInfo" => {
                let f: Vec<i64> = (0..4).filter_map(|i| num(desc, &format!("Uid/Fields.{i}")).map(|x| x as i64)).collect();
                if f.len() != 4 { return None; }
                let uid: String = f.iter().map(|x| format!("{:08X}", *x as i32 as u32)).collect();
                let hex = |p: &str| at(desc, p).and_then(|n| n.text()).and_then(unhex);
                let state = match (hex("Preset/Vst3Preset/ProcessorState"), hex("Preset/Vst3Preset/ControllerState")) {
                    (Some(comp), ctrl) => {
                        let ctrl = ctrl.unwrap_or_default();
                        let mut b = b"DBV3".to_vec();
                        b.extend((comp.len() as u32).to_le_bytes()); b.extend(&comp);
                        b.extend((ctrl.len() as u32).to_le_bytes()); b.extend(&ctrl);
                        Some(b)
                    }
                    _ => None,
                };
                (format!("VST3:{uid}"), "VST3", state, num(desc, "DeviceType") == Some(1.0))
            }
            "AuPluginInfo" => {
                let code = |k: &str| num(desc, k).map(|n| crate::dawproject::read::fourcc(n as i64 as u32)).filter(|c| crate::dawproject::read::is_code(c));
                let (Some(ty), Some(sub), Some(man)) = (code("ComponentType"), code("ComponentSubType"), code("ComponentManufacturer")) else { return None };
                let buf = at(desc, "Preset/AuPreset/Buffer").and_then(|n| n.text()).and_then(unhex)
                    .filter(|b| b.starts_with(b"bplist") || b.starts_with(b"<?xml"));
                let inst = matches!(ty.as_str(), "aumu" | "aumi");
                (format!("AU:{ty}:{sub}:{man}"), "AU", buf, inst)
            }
            "VstPluginInfo" => { self.changed_once("VST2 plug-ins were left out (Togeda runs VST3, AU and CLAP)."); return None; }
            _ => return None,
        };
        let mut b64 = state.as_ref().map(|s| base64::engine::general_purpose::STANDARD.encode(s));
        if b64.as_ref().is_some_and(|b| b.len() > project::edit::kit::MAX_FX_STATE) {
            self.changed.push(format!("{track}: the settings of {name} are too large to keep; it loads with its defaults."));
            b64 = None;
        }
        let mut params = BTreeMap::new();
        for p in at(d, "ParameterList").into_iter().flat_map(kids) {
            let Some(pid) = num(p, "ParameterId").filter(|x| *x >= 0.0).map(|x| (x as i64).to_string()) else { continue };
            if let Some(id) = target_id(p, "ParameterValue/AutomationTarget") { targets.insert(id, Target::Fx { key: key.clone(), param: pid.clone(), conv: standins::same }); }
            if b64.is_none() { if let Some(v) = num(p, "ParameterValue/Manual") { params.insert(pid, v.clamp(0.0, 1.0)); } }
        }
        Some(PlanFx { key, plugin, name, vendor: String::new(), format: format.into(), bypass: off, state: b64, params, inst })
    }

    /// A track: mixer, devices, clips (or its freeze audio), take lanes, Session View slots, automation.
    fn track(&mut self, n: N, returns: &[String], pre: &[bool], keep_ids: &BTreeSet<String>) -> Vec<PlanTrack> {
        let kind = tag(&n);
        let Some(key) = n.attribute("Id").map(str::to_string) else { return vec![] };
        let name = val(n, "Name/UserName").filter(|s| !s.trim().is_empty()).or(val(n, "Name/EffectiveName")).unwrap_or("Track").chars().take(64).collect::<String>();
        let mixer = at(n, "DeviceChain/Mixer");
        let mut t = PlanTrack { key: key.clone(), name: name.clone(), is_return: kind == "ReturnTrack", group: kind == "GroupTrack", midi: kind == "MidiTrack",
            color: color_hex(num(n, "Color").or(num(n, "ColorIndex"))), ..Default::default() };
        t.parent = num(n, "TrackGroupId").filter(|g| *g >= 0.0).map(|g| (g as i64).to_string());
        let mut mix = (0.0, 0.0, false);
        if let Some(m) = mixer {
            mix.0 = gain_db(num(m, "Volume/Manual").unwrap_or(1.0));
            mix.1 = num(m, "Pan/Manual").unwrap_or(0.0).clamp(-1.0, 1.0);
            mix.2 = flag(m, "Speaker/Manual") == Some(false);
        }
        // Where it plays: another track (Live's "Track.<id>"), else Main or its group.
        if let Some(to) = val(n, "DeviceChain/AudioOutputRouting/Target").and_then(|s| s.split("Track.").nth(1)).map(|s| s.chars().take_while(char::is_ascii_digit).collect::<String>()) {
            if keep_ids.contains(&to) { t.out = Some(to); }
        }
        // Automation targets.
        let mut targets: HashMap<String, Target> = HashMap::new();
        let mut vol_mod = None;
        if let Some(m) = mixer {
            if let Some(id) = target_id(m, "Volume/AutomationTarget") { targets.insert(id, Target::Vol); }
            vol_mod = target_id(m, "Volume/ModulationTarget");
            if let Some(id) = target_id(m, "Pan/AutomationTarget") { targets.insert(id, Target::Pan); }
            if let Some(id) = target_id(m, "Speaker/AutomationTarget") { targets.insert(id, Target::Skip("mute")); }
            if let Some(id) = target_id(m, "CrossFadeState/AutomationTarget") { targets.insert(id, Target::Skip("crossfader")); }
            for (i, h) in at(m, "Sends").into_iter().flat_map(kids).enumerate() {
                if let Some(id) = target_id(h, "Send/AutomationTarget") { targets.insert(id, Target::Skip("send levels")); }
                let g = num(h, "Send/Manual").unwrap_or(0.0);
                if g > 0.000_317 { if let Some(r) = returns.get(i) { t.sends.push(PlanSend { to: r.clone(), db: gain_db(g), pre: pre.get(i).copied().unwrap_or(false) }); } }
            }
        }
        // A frozen track plays its freeze audio and leaves its devices out (they're in the audio).
        let frozen = flag(n, "Freeze").unwrap_or(false);
        let mut left = vec![];
        let mut split_into: Vec<Branch> = vec![];
        if frozen {
            t.midi = false;
            self.changed.push(format!("{name} was frozen in Live: its freeze audio plays and its devices stay out."));
        } else {
            let devs: Vec<N> = at(n, "DeviceChain/DeviceChain/Devices").into_iter().flat_map(kids).collect();
            let (mut fx, mut racks) = (vec![], vec![]);
            // An Instrument Rack with chains side by side: the track becomes a group, each chain a MIDI track in it.
            let split = if t.midi { devs.iter().position(|d| tag(d) == "InstrumentGroupDevice" && flag(*d, "On/Manual") != Some(false) && used_branches(*d).len() > 1) } else { None };
            if let Some(i) = split {
                let rack = devs[i];
                let rack_name = val(rack, "UserName").filter(|s| !s.trim().is_empty()).unwrap_or("Instrument Rack").to_string();
                let used = used_branches(rack);
                for (j, b) in used.iter().enumerate() {
                    let bname: String = val(*b, "Name/UserName").filter(|s| !s.trim().is_empty()).or(val(*b, "Name/EffectiveName")).filter(|s| !s.trim().is_empty())
                        .map(str::to_string).unwrap_or_else(|| format!("{name} {}", j + 1)).chars().take(64).collect();
                    let mut bmix = (gain_db(num(*b, "MixerDevice/Volume/Manual").unwrap_or(1.0)), num(*b, "MixerDevice/Panorama/Manual").unwrap_or(0.0).clamp(-1.0, 1.0),
                        flag(*b, "MixerDevice/Speaker/Manual") == Some(false));
                    let (mut bfx, mut bracks) = (vec![], vec![]);
                    self.chain_list(&devs[..i], &bname, &mut bfx, &mut bracks, &mut targets, &mut left, &mut bmix, false);
                    let pre: Vec<String> = bfx.iter().map(|f| f.key.clone()).collect();
                    let inner: Vec<N> = rack_chain(*b).into_iter().flat_map(kids).collect();
                    self.chain_list(&inner, &bname, &mut bfx, &mut bracks, &mut targets, &mut left, &mut bmix, false);
                    let range = |p: &str, lo: i64| (num(*b, &format!("ZoneSettings/{p}/Min")).map_or(lo, |x| x as i64), num(*b, &format!("ZoneSettings/{p}/Max")).map_or(127, |x| x as i64));
                    split_into.push(Branch { name: bname, pre, fx: bfx, racks: bracks, mix: bmix, keys: range("KeyRange", 0), vels: range("VelocityRange", 1) });
                }
                self.changed.push(format!("{name}: {rack_name} has {} chains side by side; each plays as its own track in the group {name}.", used.len()));
                self.chain_list(&devs[i + 1..], &name, &mut fx, &mut racks, &mut targets, &mut left, &mut mix, false);
            } else {
                self.chain_list(&devs, &name, &mut fx, &mut racks, &mut targets, &mut left, &mut mix, false);
            }
            // A MIDI track's first plug-in instrument gets the notes.
            if t.midi { if let Some(f) = fx.iter_mut().find(|f| f.inst) { f.inst = true; } }
            for f in fx.iter_mut() { if !t.midi { f.inst = false; } }
            t.fx = fx; t.racks = racks;
        }
        // Device parameters with no lane here.
        for d in at(n, "DeviceChain/DeviceChain/Devices").into_iter().flat_map(|d| d.descendants()).filter(|d| tag(d) == "AutomationTarget") {
            if let Some(id) = d.attribute("Id") { targets.entry(id.to_string()).or_insert(Target::Skip("Live device parameters")); }
        }
        (t.volume_db, t.pan, t.mute) = (mix.0.clamp(-200.0, 24.0), mix.1, mix.2);
        if !left.is_empty() { self.live.push((name.clone(), left)); }

        // The track's automation first; clip envelopes then take over their clips' time.
        let mut lanes: Vec<(String, Events)> = envelopes(n).into_iter().collect();
        lanes.sort_by(|a, b| a.0.cmp(&b.0));
        for (id, ev) in lanes {
            let Some(tg) = targets.get(&id).cloned() else { continue };
            if frozen && matches!(tg, Target::Fx { .. }) { continue; }
            if let Some(a) = self.lane(&tg, &ev) { merge_lane(&mut t.auto, a, f64::NEG_INFINITY, f64::NEG_INFINITY); }
        }
        // Clips.
        let seq = if frozen { at(n, "DeviceChain/FreezeSequencer") } else { at(n, "DeviceChain/MainSequencer") };
        let arr = seq.and_then(|s| at(s, "Sample/ArrangerAutomation/Events")).into_iter().chain(seq.and_then(|s| at(s, "ClipTimeable/ArrangerAutomation/Events")));
        for ev in arr.collect::<Vec<_>>() { self.arrangement(Some(ev), &mut t, None, &targets, vol_mod.as_deref()); }
        // Pick 8: take lanes, each its own lane; the track's clips are what Live's comp plays.
        if !frozen {
            for (i, lane) in at(n, "TakeLanes/TakeLanes").into_iter().flat_map(kids).enumerate() {
                let lname = val(lane, "Name").filter(|s| !s.is_empty()).map(str::to_string).unwrap_or_else(|| format!("Take {}", i + 1));
                t.lanes.push(lname);
                self.arrangement(at(lane, "ClipAutomation/Events"), &mut t, Some(i), &targets, vol_mod.as_deref());
            }
        }
        // Pick 7: Session View clips, one slot per scene.
        for (scene, slot) in seq.and_then(|s| at(s, "ClipSlotList")).into_iter().flat_map(kids).enumerate() {
            if scene >= MAX_SCENES { break; }
            let Some(c) = at(slot, "ClipSlot/Value").and_then(|v| kids(v).next()) else { continue };
            match tag(&c) {
                "AudioClip" => {
                    let (cs, looped, len) = self.audio(c, 0.0, 0.0, true);
                    if let Some(clip) = cs.into_iter().next() { t.slots.push(PlanSlot { scene, clip, looped, len, midi: None }); }
                }
                "MidiClip" => {
                    let (ls, le) = (num(c, "Loop/LoopStart").unwrap_or(0.0), num(c, "Loop/LoopEnd").unwrap_or(0.0));
                    let looped = flag(c, "Loop/LoopOn").unwrap_or(false);
                    let c0 = if looped { ls } else { ls + num(c, "Loop/StartRelative").unwrap_or(0.0) };
                    let beats = (le - c0).max(0.0);
                    if beats <= 0.0 { continue; }
                    self.count_cc(c);
                    let notes = notes_in(&clip_notes(c), &[Piece { c0, c1: le, a: 0.0 }], 0.0, &mut self.notes_left);
                    let name = val(c, "Name").unwrap_or("").chars().take(64).collect();
                    t.slots.push(PlanSlot { scene, looped, len: 0.0, midi: Some(PlanMidi { name, start: 0.0, beats, notes, lane: None, mute: false }), ..Default::default() });
                }
                _ => {}
            }
        }

        if split_into.is_empty() { return vec![t]; }
        Self::split(t, split_into)
    }

    /// The track as a group of its rack's chains: each chain a MIDI track with the notes in its key and velocity zones.
    fn split(mut g: PlanTrack, chains: Vec<Branch>) -> Vec<PlanTrack> {
        let inside = |b: &Branch, p: &PlanNote| (b.keys.0..=b.keys.1).contains(&p.p) && (b.vels.0..=b.vels.1).contains(&p.v);
        let keep = |b: &Branch, m: &PlanMidi| PlanMidi { notes: m.notes.iter().filter(|p| inside(b, p)).cloned().collect(), ..m.clone() };
        let mut out = vec![];
        for (j, b) in chains.iter().enumerate() {
            let mut fx = b.fx.clone();
            if let Some(f) = fx.iter_mut().find(|f| f.inst) { f.inst = true; }
            let keys: BTreeSet<String> = fx.iter().map(|f| format!("fx:{}:", f.key)).collect();
            let mut auto: Vec<PlanAuto> = g.auto.iter().filter(|a| keys.iter().any(|k| a.target.starts_with(k.as_str()))).cloned().collect();
            // The plug-ins before the rack are copied into every chain, but their lanes name the last chain's copies.
            if let Some(last) = chains.last().filter(|_| j + 1 < chains.len()) {
                for (theirs, mine) in last.pre.iter().zip(&b.pre) {
                    let (from, to) = (format!("fx:{theirs}:"), format!("fx:{mine}:"));
                    auto.extend(g.auto.iter().filter_map(|a| a.target.strip_prefix(from.as_str()).map(|p| PlanAuto { target: format!("{to}{p}"), ..a.clone() })));
                }
            }
            out.push(PlanTrack { key: format!("{}.{j}", g.key), name: b.name.clone(), color: g.color.clone(), midi: true, parent: Some(g.key.clone()),
                volume_db: b.mix.0.clamp(-200.0, 24.0), pan: b.mix.1, mute: b.mix.2, fx, racks: b.racks.clone(), auto,
                midi_clips: g.midi_clips.iter().map(|m| keep(b, m)).collect(), lanes: g.lanes.clone(),
                slots: g.slots.iter().filter(|s| s.midi.is_some()).map(|s| PlanSlot { midi: s.midi.as_ref().map(|m| keep(b, m)), ..s.clone() }).collect(),
                ..Default::default() });
        }
        g.auto.retain(|a| !a.target.starts_with("fx:") || g.fx.iter().any(|f| a.target.starts_with(&format!("fx:{}:", f.key))));
        g.group = true; g.midi = false; g.midi_clips.clear(); g.lanes.clear(); g.slots.retain(|s| s.midi.is_none());
        for f in g.fx.iter_mut() { f.inst = false; }
        out.insert(0, g);
        out
    }
}

/// One chain of a split Instrument Rack.
struct Branch { name: String, pre: Vec<String>, fx: Vec<PlanFx>, racks: Vec<(String, Vec<String>)>, mix: (f64, f64, bool), keys: (i64, i64), vels: (i64, i64) }

/// A rack's chains that hold devices; when some are soloed, only those (as Live plays them).
fn used_branches<'a, 'i>(d: N<'a, 'i>) -> Vec<N<'a, 'i>> {
    let used: Vec<N> = at(d, "Branches").into_iter().flat_map(kids).filter(|b| rack_chain(*b).is_some_and(|c| kids(c).next().is_some())).collect();
    let solo: Vec<N> = used.iter().copied().filter(|b| flag(*b, "IsSoloed") == Some(true)).collect();
    if solo.is_empty() { used } else { solo }
}

/// Adds a lane, or for a clip envelope (`from`..`to` in seconds) writes its points into that stretch of the lane.
fn merge_lane(auto: &mut Vec<PlanAuto>, a: PlanAuto, from: f64, to: f64) {
    match auto.iter_mut().find(|x| x.target == a.target) {
        None => auto.push(a),
        Some(x) => {
            x.points.retain(|p| p.0 < from || p.0 > to);
            x.points.extend(a.points);
            x.points.sort_by(|p, q| p.0.total_cmp(&q.0));
        }
    }
}

/// A rack branch's devices.
fn rack_chain<'a, 'i>(b: N<'a, 'i>) -> Option<N<'a, 'i>> { at(b, "DeviceChain").and_then(|c| kids(c).next()).and_then(|c| kid(c, "Devices")) }

fn unhex(s: &str) -> Option<Vec<u8>> {
    let h: Vec<u8> = s.bytes().filter(|c| !c.is_ascii_whitespace()).collect();
    if h.is_empty() || h.len() % 2 != 0 { return None; }
    h.chunks(2).map(|p| u8::from_str_radix(std::str::from_utf8(p).ok()?, 16).ok()).collect()
}
fn plugin_name(d: N) -> Option<String> {
    let desc = at(d, "PluginDesc").and_then(|p| kids(p).next())?;
    val(desc, "Name").or(val(desc, "PlugName")).map(str::to_string)
}

/// Pick 8: a groove from the pool as 16 offsets (a fraction of a 16th) and accents, folded onto one bar of 16ths.
fn groove(g: N) -> Option<serde_json::Value> {
    let name: String = val(g, "Name")?.chars().take(64).collect();
    let clip = at(g, "Clip/Value").and_then(|v| kids(v).next())?;
    let (mut off, mut acc, mut n) = ([0.0f64; 16], [0.0f64; 16], [0usize; 16]);
    for note in clip_notes(clip) {
        let i = (note.t * 4.0).round();
        let s = (i as i64).rem_euclid(16) as usize;
        off[s] += (note.t * 4.0 - i).clamp(-0.5, 0.5);
        acc[s] += note.v as f64 / 127.0;
        n[s] += 1;
    }
    if n.iter().all(|k| *k == 0) { return None; }
    let r = |x: f64| (x * 1000.0).round() / 1000.0;
    let offsets: Vec<f64> = (0..16).map(|i| if n[i] > 0 { r(off[i] / n[i] as f64) } else { 0.0 }).collect();
    let accents: Vec<f64> = (0..16).map(|i| if n[i] > 0 { r(acc[i] / n[i] as f64) } else { 0.0 }).collect();
    Some(serde_json::json!({ "name": name, "offsets": offsets, "accents": accents }))
}

/// Reads a Live Set (the gunzipped XML's root element, `Ableton`) into a plan. Samples are found through `finder`.
pub fn build(root: N, finder: &mut Finder) -> Plan {
    let mut plan = Plan { app: root.attribute("Creator").unwrap_or("Ableton Live").to_string(), ..Default::default() };
    let Some(ls) = kid(root, "LiveSet") else { return plan };
    let main = kid(ls, "MainTrack").or_else(|| kid(ls, "MasterTrack"));
    let mm = main.and_then(|m| at(m, "DeviceChain/Mixer"));

    // Tempo and signatures, with their automation.
    let main_env = main.map(envelopes).unwrap_or_default();
    let bpm0 = mm.and_then(|m| num(m, "Tempo/Manual")).unwrap_or(120.0).clamp(20.0, 999.0);
    let tempo_ev = mm.and_then(|m| target_id(m, "Tempo/AutomationTarget")).and_then(|id| main_env.get(&id).cloned()).unwrap_or_default();
    let mut tp: Vec<(f64, f64, bool)> = vec![];
    for (i, e) in tempo_ev.iter().enumerate() {
        let b = if e.0.is_infinite() { if tempo_ev.get(i + 1).is_some_and(|n| n.0 <= 0.0) { continue } else { 0.0 } } else { e.0.max(0.0) };
        // A jump (two points at one time) ramps over a hundredth of a beat.
        let b = match tp.last() { Some(l) if b <= l.0 => l.0 + 0.01, _ => b };
        tp.push((b, e.1.clamp(20.0, 999.0), true));
    }
    plan.bpm = tp.first().map_or(bpm0, |p| p.1);
    if tp.iter().any(|p| p.1 != plan.bpm) { plan.tempo = tp; }
    let sig_v = mm.and_then(|m| num(m, "TimeSignature/Manual")).unwrap_or(201.0);
    plan.sig = sig_of(sig_v);
    if let Some(ev) = mm.and_then(|m| target_id(m, "TimeSignature/AutomationTarget")).and_then(|id| main_env.get(&id)) {
        for e in ev { let (n, d) = sig_of(e.1); if e.0.is_infinite() || e.0 <= 0.0 { plan.sig = (n, d); } else { plan.sigs.push((e.0, n, d)); } }
    }
    let tempo = Tempo::new(plan.bpm, &plan.tempo);
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64);
    let mut r = Reader { tempo, bpm: plan.bpm, finder, changed: vec![], skipped: vec![], live: vec![], stands: vec![], utility: 0, auto_left: BTreeSet::new(), clip_auto: 0, cc_lanes: 0, transposed: 0, notes_left: 0, key_n: 0, stamp };

    // Tracks; returns first so sends know where they go.
    let nodes: Vec<N> = kid(ls, "Tracks").into_iter().flat_map(kids).filter(|t| matches!(tag(t), "AudioTrack" | "MidiTrack" | "GroupTrack" | "ReturnTrack")).collect();
    let ret_nodes: Vec<N> = nodes.iter().copied().filter(|t| tag(t) == "ReturnTrack").collect();
    if ret_nodes.len() > MAX_RETURNS { r.skipped.push(format!("{} return tracks past the first {MAX_RETURNS}", ret_nodes.len() - MAX_RETURNS)); }
    let returns: Vec<String> = ret_nodes.iter().filter_map(|t| t.attribute("Id").map(str::to_string)).collect();
    let pre: Vec<bool> = kid(ls, "SendsPre").into_iter().flat_map(kids).map(|p| p.attribute("Value") == Some("true")).collect();
    let keep: BTreeSet<String> = nodes.iter().filter(|t| tag(t) != "ReturnTrack" || returns.iter().take(MAX_RETURNS).any(|r| Some(r.as_str()) == t.attribute("Id"))).filter_map(|t| t.attribute("Id").map(str::to_string)).collect();
    let usable: Vec<String> = returns.iter().take(MAX_RETURNS).cloned().collect();
    for n in &nodes {
        if !keep.contains(n.attribute("Id").unwrap_or("")) { continue; }
        plan.tracks.extend(r.track(*n, &usable, &pre, &keep));
    }

    // Main: volume, plug-ins, automation.
    if let Some(m) = main {
        let mut mix = (mm.and_then(|x| num(x, "Volume/Manual")).map_or(0.0, gain_db), 0.0, false);
        let mut targets: HashMap<String, Target> = HashMap::new();
        if let Some(id) = mm.and_then(|x| target_id(x, "Volume/AutomationTarget")) { targets.insert(id, Target::Vol); }
        let (mut fx, mut racks, mut left) = (vec![], vec![], vec![]);
        r.chain(at(m, "DeviceChain/DeviceChain/Devices"), "Main", &mut fx, &mut racks, &mut targets, &mut left, &mut mix, false);
        for f in fx.iter_mut() { f.inst = false; }
        if !left.is_empty() { r.live.push(("Main".into(), left)); }
        plan.main.volume_db = mix.0.clamp(-96.0, 6.0);
        plan.main.fx = fx;
        let mut lanes: Vec<(&String, &Events)> = main_env.iter().collect();
        lanes.sort_by(|a, b| a.0.cmp(b.0));
        for (id, ev) in lanes { if let Some(tg) = targets.get(id).cloned() { if let Some(a) = r.lane(&tg, ev) { plan.main.auto.push(a); } } }
    }

    // Scenes and locators.
    plan.scenes = match kid(ls, "Scenes") {
        Some(s) => kids(s).map(|x| val(x, "Name").unwrap_or("").to_string()).collect(),
        None => kid(ls, "SceneNames").into_iter().flat_map(kids).map(|x| x.attribute("Value").unwrap_or("").to_string()).collect(),
    };
    plan.scenes.truncate(MAX_SCENES);
    for l in at(ls, "Locators/Locators").into_iter().flat_map(kids) {
        if let Some(t) = num(l, "Time") { plan.markers.push((r.sec(t.max(0.0)), val(l, "Name").unwrap_or("").chars().take(64).collect())); }
    }
    plan.grooves = at(ls, "GroovePool/Grooves").into_iter().flat_map(kids).filter_map(groove).take(64).collect();

    // The report.
    if !r.stands.is_empty() {
        let mut kinds: Vec<(String, String, usize)> = vec![];
        for (l, a) in &r.stands { match kinds.iter_mut().find(|k| &k.0 == l) { Some(k) => k.2 += 1, None => kinds.push((l.clone(), a.clone(), 1)) } }
        let list: Vec<String> = kinds.iter().map(|(l, a, n)| format!("{l} as {a}{}", if *n > 1 { format!(" ({n})") } else { String::new() })).collect();
        r.changed.push(format!("Live's {} play{} through Apple's plug-ins: close, not the same sound.", list.join(", "), if r.stands.len() == 1 { "s" } else { "" }));
    }
    if r.utility > 0 { r.changed.push(format!("Utility's gain and balance went into the track's volume and pan ({}).", r.utility)); }
    if !r.live.is_empty() {
        let mut seen = BTreeSet::new();
        let names: Vec<&str> = r.live.iter().flat_map(|(_, l)| l.iter().map(String::as_str)).filter(|n| seen.insert(*n)).collect();
        let shown: Vec<&str> = names.iter().take(8).copied().collect();
        let more = if names.len() > shown.len() { format!(" and {} more", names.len() - shown.len()) } else { String::new() };
        let tracks: Vec<&str> = r.live.iter().map(|(t, _)| t.as_str()).collect();
        r.skipped.push(format!("Live's own devices on {} ({}{more}): freeze {} in Live before opening to keep {} sound",
            if tracks.len() == 1 { tracks[0].to_string() } else { format!("{} tracks", tracks.len()) }, shown.join(", "),
            if tracks.len() == 1 { "the track" } else { "those tracks" }, if tracks.len() == 1 { "its" } else { "their" }));
    }
    if !r.auto_left.is_empty() { r.skipped.push(format!("automation of {}", r.auto_left.iter().copied().collect::<Vec<_>>().join(", "))); }
    if r.clip_auto > 0 { r.skipped.push(format!("{} clip envelope{} on Live's own device parameters", r.clip_auto, if r.clip_auto == 1 { "" } else { "s" })); }
    if r.cc_lanes > 0 { r.skipped.push(format!("{} MIDI clip envelope{} (pitch bend and controllers)", r.cc_lanes, if r.cc_lanes == 1 { "" } else { "s" })); }
    if r.notes_left > 0 { r.changed.push(format!("{} notes past {NOTES_PER_CLIP_MAX} in one clip were left out.", r.notes_left)); }
    if r.transposed > 0 { r.changed.push(format!("{} unwarped clip{} Live played at another pitch play{} at their own speed.", r.transposed, if r.transposed == 1 { "" } else { "s" }, if r.transposed == 1 { "s" } else { "" })); }
    plan.changed = r.changed;
    plan.skipped = r.skipped;
    plan
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_looped_clip_plays_from_its_start_marker_then_the_loop() {
        let p = passes(10.0, 10.0, 0.0, 4.0, 2.0, true);
        let got: Vec<(f64, f64, f64)> = p.iter().map(|x| (x.c0, x.c1, x.a)).collect();
        assert_eq!(got, vec![(2.0, 4.0, 10.0), (0.0, 4.0, 12.0), (0.0, 4.0, 16.0)]);
    }
    #[test]
    fn signatures_read_as_live_writes_them() {
        assert_eq!(sig_of(201.0), (4, 4));
        assert_eq!(sig_of(2.0 + 99.0 * 3.0), (3, 8));
        assert_eq!(sig_of(6.0 + 99.0 * 3.0), (7, 8));
    }
}

#[cfg(test)]
mod split_tests {
    use super::*;

    #[test]
    fn every_chain_keeps_the_automation_of_its_copy_of_a_plug_in_before_the_rack() {
        let fx = |k: &str| PlanFx { key: k.into(), plugin: "VST3:AA".into(), ..Default::default() };
        let branch = |pre: &str, inst: &str| Branch { name: inst.into(), pre: vec![pre.into()], fx: vec![fx(pre), fx(inst)], racks: vec![], mix: (0.0, 0.0, false), keys: (0, 127), vels: (1, 127) };
        // The lane names the last chain's copy, as the reader leaves it.
        let g = PlanTrack { key: "k".into(), midi: true, auto: vec![PlanAuto { target: "fx:p2:7".into(), name: "Cutoff".into(), points: vec![] }], ..Default::default() };
        let out = Reader::split(g, vec![branch("p1", "i1"), branch("p2", "i2")]);
        let lanes = |n: usize| out[n].auto.iter().map(|a| a.target.clone()).collect::<Vec<_>>();
        assert_eq!(lanes(1), ["fx:p1:7"]);
        assert_eq!(lanes(2), ["fx:p2:7"]);
        assert!(lanes(0).is_empty(), "the group has no copy of it");
    }

    #[test]
    fn a_clip_keeps_at_most_a_clips_worth_of_notes_and_counts_the_rest() {
        let notes: Vec<PlanNote> = (0..10).map(|i| PlanNote { t: i as f64 * 0.1, d: 0.1, p: 60, v: 100, ..Default::default() }).collect();
        let pieces: Vec<Piece> = (0..3000).map(|i| Piece { c0: 0.0, c1: 1.0, a: i as f64 }).collect();
        let mut left = 0;
        let got = notes_in(&notes, &pieces, 0.0, &mut left);
        assert_eq!((got.len(), left), (NOTES_PER_CLIP_MAX, 30_000 - NOTES_PER_CLIP_MAX));
    }
}
