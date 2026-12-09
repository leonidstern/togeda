//! Reads a DAWproject's project.xml into a plan (web arrange/dawproject/read.ts): audio tracks, returns, groups, clips with
//! fades and warp maps, volume, pan, mute, sends, automation, plug-ins with their settings, Session View scenes, markers,
//! tempo map and signature changes, MIDI tracks with their notes and instrument. What Togeda can't play (the other DAW's own devices, VCAs, video) goes in the
//! report. Times: DAWproject nests timelines in beats or seconds; every timeline carries how its local time maps to
//! absolute seconds through the file's tempo map, so each clip lands where it was heard.
use project::util::plural;
use base64::Engine as _;
use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::rc::Rc;

/// A parsed element, owned so the walk can hold references into it.
#[derive(Default)]
pub struct El { pub name: String, pub attrs: HashMap<String, String>, pub children: Vec<El>, pub text: String }
impl El {
    pub fn from(n: roxmltree::Node) -> El {
        El { name: n.tag_name().name().to_string(), attrs: n.attributes().map(|a| (a.name().to_string(), a.value().to_string())).collect(),
            text: n.children().filter(|c| c.is_text()).filter_map(|c| c.text()).collect(),
            children: n.children().filter(|c| c.is_element()).map(El::from).collect() }
    }
    fn a(&self, k: &str) -> Option<&str> { self.attrs.get(k).map(String::as_str) }
    fn kid(&self, name: &str) -> Option<&El> { self.children.iter().find(|c| c.name == name) }
    fn kids<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a El> { self.children.iter().filter(move |c| c.name == name) }
    fn n(&self, k: &str) -> Option<f64> { num(self.a(k)) }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Unit { Beats, Seconds }
fn unit_of(s: Option<&str>) -> Option<Unit> { match s { Some("beats") => Some(Unit::Beats), Some("seconds") => Some(Unit::Seconds), _ => None } }
fn num(s: Option<&str>) -> Option<f64> { let s = s?.trim(); if s.is_empty() { return None; } s.parse::<f64>().ok().filter(|x| x.is_finite()) }
fn xs_bool(s: Option<&str>) -> Option<bool> { match s? { "true" | "1" => Some(true), "false" | "0" => Some(false), _ => None } }

/// The warp mode an audio `algorithm` names: ours and other DAWs' words for the same ideas.
pub fn warp_mode(algorithm: Option<&str>) -> &'static str {
    let a: String = algorithm.unwrap_or("").to_lowercase().chars().filter(|c| c.is_ascii_lowercase()).collect();
    if ["repitch", "varispeed", "resample", "tape", "raw"].iter().any(|k| a.contains(k)) { "repitch" }
    else if ["beats", "slice", "slicing", "drum", "rhythm", "transient"].iter().any(|k| a.contains(k)) { "beats" }
    else { "complex" }
}

#[derive(Clone, Debug, Default)]
pub struct PlanFx {
    pub key: String, pub plugin: String, pub name: String, pub vendor: String, pub format: String, pub bypass: bool, pub state: Option<String>, pub params: BTreeMap<String, f64>,
    /// An instrument (first on a MIDI track; it gets the notes).
    pub inst: bool,
}
/// One lane: `target` is "vol", "pan" or "fx:<slot key>:<param id>"; points are (absolute seconds, value, hold).
#[derive(Clone, Debug)]
pub struct PlanAuto { pub target: String, pub name: String, pub points: Vec<(f64, f64, bool)> }
#[derive(Clone, Debug, Default)]
pub struct PlanClip {
    pub file: String, pub name: String, pub start: f64, pub length: f64, pub offset: f64, pub fade_in: f64, pub fade_out: f64,
    /// (seconds from the clip's start, source seconds) for audio that doesn't play at its natural speed.
    pub warp: Option<Vec<(f64, f64)>>, pub mode: &'static str,
    /// The audio's own length in seconds, as the file declares it (for formats read later).
    pub declared: Option<f64>,
    /// The take lane it sits on (an index into its track's `lanes`), else the track's own clips.
    pub lane: Option<usize>,
    /// Clip gain in dB, and a gain line through it: (source seconds, dB).
    pub gain_db: f64, pub gp: Vec<(f64, f64)>,
    pub mute: bool,
    /// Semitones a warped clip plays up or down.
    pub transpose: f64,
    /// A looping clip (Live's Loop): one clip that plays its loop again and again. Then `offset` is where it starts in
    /// the file, fades are in source seconds, and `warp` is unused.
    pub lp: Option<PlanLoop>,
}
/// A clip's loop, in the file's seconds.
#[derive(Clone, Debug, Default)]
pub struct PlanLoop {
    /// Warp markers over everything it plays: (beats from the first, source seconds); empty when it isn't warped.
    pub marks: Vec<(f64, f64)>,
    /// The loop's start and length, and the source it plays in all (each pass added up).
    pub a: f64, pub len: f64, pub played: f64,
}
/// A MIDI note: pitch, start and length in beats from the clip's start, velocity, chance (0-1, None: always).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PlanNote { pub p: i64, pub t: f64, pub d: f64, pub v: i64, pub c: Option<f64> }
/// A MIDI clip: where it starts (absolute seconds) and how many beats it lasts, with its notes as they play.
#[derive(Clone, Debug, Default)]
pub struct PlanMidi { pub name: String, pub start: f64, pub beats: f64, pub notes: Vec<PlanNote>, pub lane: Option<usize>, pub mute: bool }
#[derive(Clone, Debug, Default)]
pub struct PlanSlot {
    pub scene: usize, pub clip: PlanClip, pub looped: bool, pub len: f64,
    /// A MIDI slot clip (then `clip` is unused): its notes and length in beats.
    pub midi: Option<PlanMidi>,
}
#[derive(Clone, Debug)]
pub struct PlanSend { pub to: String, pub db: f64, pub pre: bool }
#[derive(Clone, Debug, Default)]
pub struct PlanTrack {
    pub key: String, pub is_return: bool, pub name: String, pub color: Option<String>, pub volume_db: f64, pub pan: f64, pub mute: bool,
    pub fx: Vec<PlanFx>, pub clips: Vec<PlanClip>, pub auto: Vec<PlanAuto>, pub sends: Vec<PlanSend>,
    pub out: Option<String>, pub group: bool, pub parent: Option<String>, pub slots: Vec<PlanSlot>,
    /// A MIDI track, its MIDI clips, its take lanes' names, and racks: (name, the plug-in keys in it, in order).
    pub midi: bool, pub midi_clips: Vec<PlanMidi>, pub lanes: Vec<String>, pub racks: Vec<(String, Vec<String>)>,
}
#[derive(Clone, Debug, Default)]
pub struct PlanMain { pub volume_db: f64, pub auto: Vec<PlanAuto>, pub fx: Vec<PlanFx> }
#[derive(Clone, Debug, Default)]
pub struct Plan {
    pub app: String, pub bpm: f64, pub sig: (u32, u32),
    /// (beat, bpm, linear) points when the tempo changes, and signature changes (beat, n, d).
    pub tempo: Vec<(f64, f64, bool)>, pub sigs: Vec<(f64, u32, u32)>,
    pub tracks: Vec<PlanTrack>, pub main: PlanMain, pub markers: Vec<(f64, String)>, pub scenes: Vec<String>,
    pub changed: Vec<String>, pub skipped: Vec<String>,
    /// Grooves for Quantize (meta `grooves`: name, 16 offsets, 16 accents).
    pub grooves: Vec<serde_json::Value>,
}

pub const MAX_RETURNS: usize = 4;
const MIN_DB: f64 = -200.0;
const MAX_RAMP_SAMPLES: f64 = 20_000.0;
const MAX_STATE: usize = 180_000;
const MAX_POINTS: usize = 10_000;
const MAX_SCENES: usize = 256;

// ---------- Tempo map ----------

#[derive(Clone, Copy)]
struct TP { beat: f64, bpm: f64, linear: bool, sec: f64 }
/// Beats and seconds through the file's tempo, constant or with automation (holds or linear ramps).
pub struct Tempo { p: Vec<TP>, coarse: Cell<bool> }
impl Tempo {
    pub fn new(base: f64, auto: &[(f64, f64, bool)]) -> Tempo {
        let mut pts: Vec<(f64, f64, bool)> = auto.iter().copied().filter(|a| a.1 > 0.0 && a.0.is_finite()).collect();
        pts.sort_by(|a, b| a.0.total_cmp(&b.0));
        if pts.is_empty() { pts.push((0.0, base, false)); }
        let mut p: Vec<TP> = pts.iter().map(|a| TP { beat: a.0, bpm: a.1, linear: a.2, sec: 0.0 }).collect();
        for i in 1..p.len() { let (a, b) = (p[i - 1], p[i]); p[i].sec = a.sec + Self::span(&a, Some(&b), b.beat); }
        let t = Tempo { p, coarse: Cell::new(false) };
        let zero = t.sec(0.0);
        let mut t = t;
        for q in t.p.iter_mut() { q.sec -= zero; }
        t
    }
    fn constant(&self) -> bool { self.p.iter().all(|q| q.bpm == self.p[0].bpm) }
    fn first(&self) -> f64 { self.p[0].bpm }
    fn points(&self) -> Vec<(f64, f64, bool)> { self.p.iter().map(|q| (q.beat, q.bpm, q.linear)).collect() }
    fn span(a: &TP, b: Option<&TP>, x: f64) -> f64 {
        if let Some(b) = b { if a.linear && b.bpm != a.bpm {
            let k = (b.bpm - a.bpm) / (b.beat - a.beat);
            return (60.0 / k) * ((a.bpm + k * (x - a.beat)) / a.bpm).ln();
        } }
        60.0 * (x - a.beat) / a.bpm
    }
    fn seg(&self, beat: bool, v: f64) -> usize {
        let (mut lo, mut hi) = (0, self.p.len() - 1);
        while lo < hi { let m = (lo + hi + 1) >> 1; let k = if beat { self.p[m].beat } else { self.p[m].sec }; if k <= v { lo = m } else { hi = m - 1 } }
        lo
    }
    pub fn sec(&self, beat: f64) -> f64 {
        let i = self.seg(true, beat); let a = &self.p[i];
        if beat < a.beat { return a.sec + 60.0 * (beat - a.beat) / a.bpm; }
        a.sec + Self::span(a, self.p.get(i + 1), beat)
    }
    pub fn beat(&self, sec: f64) -> f64 {
        let i = self.seg(false, sec); let a = &self.p[i]; let b = self.p.get(i + 1);
        match b {
            Some(b) if !(sec < a.sec) && a.linear && b.bpm != a.bpm => {
                let k = (b.bpm - a.bpm) / (b.beat - a.beat);
                a.beat + a.bpm * (((k * (sec - a.sec)) / 60.0).exp() - 1.0) / k
            }
            _ => a.beat + (sec - a.sec) * a.bpm / 60.0,
        }
    }
    /// Absolute seconds where beats-to-seconds bends: tempo points, and every quarter beat on ramps.
    fn breaks(&self) -> Vec<f64> {
        if self.constant() { return vec![]; }
        let mut ramp = 0.0;
        for (i, a) in self.p.iter().enumerate() { if let Some(b) = self.p.get(i + 1) { if a.linear && b.bpm != a.bpm { ramp += b.beat - a.beat; } } }
        let step = (ramp / MAX_RAMP_SAMPLES).max(0.25);
        self.coarse.set(step > 0.25);
        let mut out = vec![];
        for (i, a) in self.p.iter().enumerate() {
            out.push(a.sec);
            if let Some(b) = self.p.get(i + 1) { if a.linear && b.bpm != a.bpm {
                let mut x = a.beat + step;
                while x < b.beat { out.push(self.sec(x)); x += step; }
            } }
        }
        out
    }
}

// ---------- Walking the timelines ----------

type Tf = Rc<dyn Fn(f64, Unit) -> f64>;
#[derive(Clone, Copy)]
struct Fade { at: f64, len: f64, out: bool }
#[derive(Clone)]
struct Ctx {
    track: Option<String>, unit: Unit, abs: Tf, inv: Tf, from: f64, to: f64, breaks: Rc<Vec<f64>>, fades: Rc<Vec<Fade>>,
    in_clip: bool, name: String,
    /// Audio goes to the Session View slot's list, not the track's clips.
    sink: bool,
}
/// A clip's attributes, so Session View can read a slot's clip as one played once from its start.
#[derive(Clone, Default)]
struct Attrs { time: f64, play_start: f64, play_stop: Option<f64>, duration: Option<f64>, content_unit: Option<Unit>, fade_unit: Option<Unit>,
    fade_in: f64, fade_out: f64, loop_start: Option<f64>, loop_end: Option<f64>, name: String, enable: Option<bool> }
fn attrs_of(c: &El) -> Attrs {
    Attrs { time: c.n("time").unwrap_or(0.0), play_start: c.n("playStart").unwrap_or(0.0), play_stop: c.n("playStop"), duration: c.n("duration"),
        content_unit: unit_of(c.a("contentTimeUnit")), fade_unit: unit_of(c.a("fadeTimeUnit")), fade_in: c.n("fadeInTime").unwrap_or(0.0),
        fade_out: c.n("fadeOutTime").unwrap_or(0.0), loop_start: c.n("loopStart"), loop_end: c.n("loopEnd"), name: c.a("name").unwrap_or("").to_string(), enable: xs_bool(c.a("enable")) }
}

#[derive(Clone, Copy, PartialEq)]
enum Kind { Vol, Pan, Mute, Send, Fx, Other }
struct Param<'a> { el: &'a El, channel: &'a El, kind: Kind, device: Option<&'a El> }
struct RawAuto { param: String, unit: Option<String>, points: Vec<(f64, f64, bool)> }
#[derive(Default)]
struct Tally { notes: usize, clip_auto: usize, video: usize, disabled: usize, audio: Vec<PlanClip>, auto: Vec<RawAuto>, midi: Vec<PlanMidi> }
struct Info<'a> { el: &'a El, channel: Option<&'a El>, role: String, name: String, group: bool, parent: Option<usize> }

const PLUGIN_TAGS: [&str; 4] = ["Vst3Plugin", "AuPlugin", "ClapPlugin", "Vst2Plugin"];
const BUILTIN_TAGS: [&str; 6] = ["Equalizer", "Compressor", "NoiseGate", "Limiter", "BuiltinDevice", "Device"];
const CONTENT: [&str; 10] = ["Timeline", "Lanes", "Notes", "Clips", "ClipSlot", "Markers", "Warps", "Audio", "Video", "Points"];
fn devices(ch: &El) -> Vec<&El> {
    ch.kid("Devices").map(|d| d.children.iter().filter(|c| PLUGIN_TAGS.contains(&c.name.as_str()) || BUILTIN_TAGS.contains(&c.name.as_str())).collect()).unwrap_or_default()
}
fn device_off(d: &El) -> bool { d.kids("Enabled").any(|e| xs_bool(e.a("value")) == Some(false)) }
pub fn norm_path(p: &str) -> String {
    let mut s = p.replace('\\', "/");
    while let Some(r) = s.strip_prefix("./") { s = r.to_string(); }
    s.trim_start_matches('/').to_string()
}

struct Reader<'a> {
    by_id: HashMap<&'a str, &'a El>, tempo: Rc<Tempo>, arr_unit: Unit,
    infos: Vec<Info<'a>>, by_track: HashMap<String, usize>, by_channel: HashMap<String, usize>, params: HashMap<String, Param<'a>>,
    tallies: HashMap<usize, Tally>, missing: BTreeSet<String>, warped: Vec<(Option<usize>, f64)>, launcher: usize, sink: Vec<PlanClip>, sink_midi: Vec<PlanMidi>,
    have: &'a dyn Fn(&str) -> bool,
}

impl<'a> Reader<'a> {
    fn info_of(&self, id: Option<&str>) -> Option<usize> { let id = id?; self.by_track.get(id).or_else(|| self.by_channel.get(id)).copied() }
    fn tally(&mut self, id: Option<&str>) -> Option<&mut Tally> { let i = self.info_of(id)?; Some(self.tallies.entry(i).or_default()) }

    fn walk(&mut self, el: &'a El, parent: &Ctx) {
        let mut ctx = parent.clone();
        if let Some(t) = el.a("track") { ctx.track = Some(t.to_string()); }
        if let Some(u) = unit_of(el.a("timeUnit")) { ctx.unit = u; }
        match el.name.as_str() {
            "Lanes" | "Timeline" => for c in &el.children { if CONTENT.contains(&c.name.as_str()) { self.walk(c, &ctx); } },
            "Clips" => for c in el.kids("Clip") { self.clip(c, &attrs_of(c), &ctx); },
            "Notes" => self.notes(el, &ctx),
            "Audio" => self.audio(el, &ctx),
            "Warps" => self.warps(el, &ctx),
            "Points" => {
                let t = ctx.track.clone();
                if ctx.in_clip { if let Some(t) = self.tally(t.as_deref()) { t.clip_auto += 1; } } else { self.automation(el, &ctx); }
            }
            "Video" => { let t = ctx.track.clone(); if let Some(t) = self.tally(t.as_deref()) { t.video += 1; } }
            "ClipSlot" => if !ctx.sink { self.launcher += 1; },
            _ => {}
        }
    }

    /// A clip's notes (pick 2 of the Ableton import, Leo 2026-12-09): one MIDI clip for each pass of the clip, notes in
    /// beats from where that pass starts, cut at its end. Velocity is 0-1 in the file.
    fn notes(&mut self, el: &'a El, ctx: &Ctx) {
        let tempo = self.tempo.clone();
        let count = el.kids("Note").count();
        let mut list: Vec<(f64, f64, f64, f64)> = vec![];
        for n in el.kids("Note") {
            let (Some(t), Some(d), Some(k)) = (n.n("time"), n.n("duration"), n.n("key")) else { continue };
            let (s, e) = ((ctx.abs)(t, ctx.unit), (ctx.abs)(t + d.max(0.0), ctx.unit));
            if !(s.is_finite() && s >= ctx.from - 1e-9 && s < ctx.to - 1e-9) { continue; }
            list.push((s, e.min(ctx.to), k, n.n("vel").unwrap_or(0.8)));
        }
        let t = ctx.track.clone();
        let sink = ctx.sink;
        if !sink { let Some(tally) = self.tally(t.as_deref()) else { return }; tally.notes += count; }
        let start = if ctx.from.is_finite() { ctx.from } else { list.iter().map(|x| x.0).fold(0.0f64, f64::min) };
        let end = if ctx.to.is_finite() { ctx.to } else { list.iter().map(|x| x.1).fold(start, f64::max) };
        let b0 = tempo.beat(start);
        let beats = tempo.beat(end) - b0;
        if !(beats > 0.0) { return; }
        let notes = list.iter().map(|&(s, e, k, v)| PlanNote { p: k.round().clamp(0.0, 127.0) as i64, t: tempo.beat(s) - b0, d: (tempo.beat(e) - tempo.beat(s)).max(0.0),
            v: (v * 127.0).round().clamp(1.0, 127.0) as i64, c: None }).collect();
        let m = PlanMidi { name: ctx.name.clone(), start, beats, notes, lane: None, mute: false };
        // A launcher clip's notes go to its scene's slot.
        if sink { self.sink_midi.push(m); return; }
        let Some(tally) = self.tally(t.as_deref()) else { return };
        tally.midi.push(m);
    }

    fn clip(&mut self, c: &'a El, a: &Attrs, ctx: &Ctx) {
        if a.enable == Some(false) { let t = ctx.track.clone(); if let Some(t) = self.tally(t.as_deref()) { t.disabled += 1; } return; }
        let tempo = self.tempo.clone();
        let (t0, p, play_stop) = (a.time, a.play_start, a.play_stop);
        let cu = a.content_unit.unwrap_or(ctx.unit);
        let s = (ctx.abs)(t0, ctx.unit);
        let sb = tempo.beat(s);
        let ctx_unit = ctx.unit;
        let base: Tf = { let (abs, tempo) = (ctx.abs.clone(), tempo.clone()); Rc::new(move |d, u| if u == ctx_unit { abs(t0 + d, u) } else if u == Unit::Seconds { s + d } else { tempo.sec(sb + d) }) };
        let binv: Tf = { let (inv, tempo) = (ctx.inv.clone(), tempo.clone()); Rc::new(move |x, u| if u == ctx_unit { inv(x, u) - t0 } else if u == Unit::Seconds { x - s } else { tempo.beat(x) - sb }) };
        let e = match (a.duration, play_stop) {
            (Some(d), _) => (ctx.abs)(t0 + d, ctx.unit),
            (None, Some(ps)) => base(ps - p, cu),
            _ => f64::INFINITY,
        };
        let fu = a.fade_unit.unwrap_or(ctx.unit);
        let fade_len = |v: f64, at: f64| { let x = v.abs(); if fu == Unit::Seconds { x } else if at.is_finite() { (tempo.sec(tempo.beat(at) + x) - at).abs() } else { 0.0 } };
        let fi = a.fade_in;
        let fi_sec = fade_len(fi, s);
        let fo_sec = fade_len(a.fade_out, e);
        let start_win = if fi < 0.0 { s - fi_sec } else { s };

        let content: Option<&'a El> = c.children.iter().find(|k| CONTENT.contains(&k.name.as_str())).or_else(|| c.a("reference").and_then(|r| self.by_id.get(r).copied()));
        let Some(content) = content else { return };

        struct Seg { cs: f64, ce: f64, d0: f64 }
        let mut segs: Vec<Seg> = vec![];
        match (a.loop_start, a.loop_end) {
            (Some(ls), Some(le)) if le > ls => {
                if p < le { segs.push(Seg { cs: p, ce: le, d0: 0.0 }); }
                let mut d = (le - p).max(0.0);
                let mut k = 0;
                while k < 10000 && base(d, cu) < e - 1e-9 { segs.push(Seg { cs: ls, ce: le, d0: d }); k += 1; d += le - ls; }
            }
            _ => segs.push(Seg { cs: p, ce: play_stop.unwrap_or(f64::INFINITY), d0: 0.0 }),
        }
        for (k, g) in segs.iter().enumerate() {
            let from = ctx.from.max(if k == 0 { start_win } else { base(g.d0, cu) });
            let to = ctx.to.min(e).min(if g.ce.is_finite() { base(g.d0 + g.ce - g.cs, cu) } else { f64::INFINITY });
            if !(to > from + 1e-6) { continue; }
            let mut fades = (*ctx.fades).clone();
            fades.push(Fade { at: e, len: fo_sec, out: true });
            if k == 0 { fades.push(Fade { at: start_win, len: fi_sec, out: false }); }
            let (cs, d0) = (g.cs, g.d0);
            let (b2, bi2) = (base.clone(), binv.clone());
            // A shift in content units (the clip's own) as a shift in the unit `u` a caller asks in.
            let shift: Rc<dyn Fn(f64, Unit) -> f64> = { let (b, tempo) = (base.clone(), tempo.clone()); Rc::new(move |x, u| {
                if u == cu { return x; }
                let (p, q) = (b(x, cu), b(0.0, cu));
                if u == Unit::Seconds { p - q } else { tempo.beat(p) - tempo.beat(q) }
            }) };
            let (sh1, sh2) = (shift.clone(), shift);
            let inner = Ctx { unit: cu, from, to, fades: Rc::new(fades), in_clip: true, name: if a.name.is_empty() { ctx.name.clone() } else { a.name.clone() },
                abs: Rc::new(move |t, u| b2(t - cs + d0, u)), inv: Rc::new(move |x, u| bi2(x, u) - sh1(d0, u) + sh2(cs, u)), ..ctx.clone() };
            self.walk(content, &inner);
        }
    }

    fn warps(&mut self, w: &'a El, ctx: &Ctx) {
        let outer = unit_of(w.a("timeUnit")).unwrap_or(ctx.unit);
        let inner = unit_of(w.a("contentTimeUnit")).unwrap_or(Unit::Seconds);
        let mut pts: Vec<(f64, f64)> = w.kids("Warp").filter_map(|p| Some((p.n("time")?, p.n("contentTime")?))).collect();
        pts.sort_by(|a, b| a.0.total_cmp(&b.0));
        let content: Vec<&'a El> = w.children.iter().filter(|k| CONTENT.contains(&k.name.as_str())).collect();
        if pts.len() < 2 {
            // Not a usable map: one point is an offset, none plays the content as is.
            let off = pts.first().map_or(0.0, |p| p.0 - p.1);
            let (a1, i1) = (ctx.abs.clone(), ctx.inv.clone());
            let c2 = Ctx { unit: inner, abs: Rc::new(move |t, u| a1(t + off, u)), inv: Rc::new(move |x, u| i1(x, u) - off), ..ctx.clone() };
            for k in content { self.walk(k, &c2); }
            return;
        }
        let ts: Rc<Vec<f64>> = Rc::new(pts.iter().map(|p| p.0).collect());
        let cs: Rc<Vec<f64>> = Rc::new(pts.iter().map(|p| p.1).collect());
        fn lerp(x: f64, xs: &[f64], ys: &[f64]) -> f64 {
            let mut i = 1;
            while i < xs.len() - 1 && xs[i] < x { i += 1; }
            let (x0, x1) = (xs[i - 1], xs[i]);
            if x1 == x0 { ys[i] } else { ys[i - 1] + (x - x0) * (ys[i] - ys[i - 1]) / (x1 - x0) }
        }
        let mut breaks = (*ctx.breaks).clone();
        breaks.extend(ts.iter().map(|t| (ctx.abs)(*t, outer)));
        let (a1, i1, t1, c1, t2, c2s) = (ctx.abs.clone(), ctx.inv.clone(), ts.clone(), cs.clone(), ts.clone(), cs.clone());
        let c2 = Ctx { unit: inner, breaks: Rc::new(breaks),
            abs: Rc::new(move |c, _| a1(lerp(c, &c1, &t1), outer)), inv: Rc::new(move |x, _| lerp(i1(x, outer), &t2, &c2s)), ..ctx.clone() };
        for k in content { self.walk(k, &c2); }
    }

    fn audio(&mut self, a: &'a El, ctx: &Ctx) {
        let Some(f) = a.kid("File") else { return };
        let Some(raw) = f.a("path").filter(|p| !p.is_empty()) else { return };
        if ctx.track.as_deref().and_then(|t| self.info_of(Some(t))).is_none() { return; }
        let path = norm_path(raw);
        let duration = a.n("duration").unwrap_or(f64::INFINITY);
        let from = ctx.from.max((ctx.abs)(0.0, Unit::Seconds));
        let to = ctx.to.min((ctx.abs)(duration, Unit::Seconds));
        if !(to - from > 0.001) || !from.is_finite() || !to.is_finite() { return; }
        if xs_bool(f.a("external")) == Some(true) || !(self.have)(&path) { self.missing.insert(raw.to_string()); return; }
        let src0 = (ctx.inv)(from, Unit::Seconds);
        let src1 = (ctx.inv)(to, Unit::Seconds);
        let mut inside: Vec<f64> = ctx.breaks.iter().copied().filter(|b| *b > from + 1e-6 && *b < to - 1e-6).collect();
        inside.sort_by(|x, y| x.total_cmp(y)); inside.dedup();
        let ratio = (src1 - src0) / (to - from);
        let straight = (ratio - 1.0).abs() < 0.001 && inside.iter().copied().chain([(from + to) / 2.0]).all(|b| ((ctx.inv)(b, Unit::Seconds) - (src0 + b - from)).abs() < 0.0005);
        let mut warp = None;
        if !straight {
            let mut w: Vec<(f64, f64)> = vec![];
            for b in std::iter::once(from).chain(inside.iter().copied()).chain([to]) {
                let p = (b - from, (ctx.inv)(b, Unit::Seconds).clamp(0.0, duration));
                if w.last().map_or(true, |l| p.0 > l.0 + 1e-6) { w.push(p); }
            }
            if !ctx.sink { self.warped.push((self.info_of(ctx.track.as_deref()), ratio)); }
            warp = Some(w);
        }
        let fade = |out: bool, at: f64| ctx.fades.iter().filter(|x| x.out == out && (x.at - at).abs() < 0.002).map(|x| x.len).fold(0.0, f64::max);
        let stem = path.rsplit('/').next().unwrap_or("").rsplit_once('.').map_or(path.rsplit('/').next().unwrap_or(""), |x| x.0).to_string();
        let name: String = (if ctx.name.is_empty() { stem } else { ctx.name.clone() }).chars().take(64).collect();
        let len = to - from;
        let clip = PlanClip { file: path, name, start: from, length: len, offset: src0, fade_in: fade(false, from).min(len), fade_out: fade(true, to).min(len), warp,
            mode: warp_mode(a.a("algorithm")), declared: a.n("duration"), ..Default::default() };
        if ctx.sink { self.sink.push(clip); }
        else { let t = ctx.track.clone(); if let Some(t) = self.tally(t.as_deref()) { t.audio.push(clip); } }
    }

    fn automation(&mut self, points: &'a El, ctx: &Ctx) {
        let target = points.kid("Target");
        let t_id = ctx.track.clone();
        let Some(param) = target.and_then(|t| t.a("parameter")) else {
            if target.and_then(|t| t.a("expression")).is_some() { if let Some(t) = self.tally(t_id.as_deref()) { t.clip_auto += 1; } }
            return;
        };
        let Some(p) = self.params.get(param) else { return };
        let owner_id = p.channel.a("id").map(str::to_string);
        let mut out = RawAuto { param: param.to_string(), unit: points.a("unit").map(str::to_string), points: vec![] };
        for e in &points.children {
            let Some(time) = e.n("time") else { continue };
            // "-inf" dB is silence (CD-4): the lane's dB clamp makes it -200.
            let Some(value) = e.n("value").or(match e.a("value").map(str::trim) {
                Some("true") => Some(1.0), Some("false") => Some(0.0), Some("inf") => Some(f64::INFINITY), Some("-inf") => Some(f64::NEG_INFINITY), _ => None,
            }) else { continue };
            out.points.push(((ctx.abs)(time, ctx.unit), value, e.a("interpolation") != Some("linear")));
        }
        out.points.sort_by(|x, y| x.0.total_cmp(&y.0));
        if out.points.is_empty() { return; }
        let owner = self.info_of(owner_id.as_deref()).or_else(|| self.info_of(t_id.as_deref()));
        if let Some(i) = owner { self.tallies.entry(i).or_default().auto.push(out); }
    }
}

pub(crate) fn to_db(v: f64, unit: Option<&str>, el: &El) -> f64 {
    let (mut x, mut u) = (v, unit.or(el.a("unit")));
    if u == Some("normalized") && el.a("unit").is_some_and(|e| e != "normalized") {
        let (lo, hi) = (el.n("min").unwrap_or(0.0), el.n("max").unwrap_or(1.0));
        x = lo + v * (hi - lo);
        u = el.a("unit");
    }
    let db = if u == Some("decibel") { x } else if x <= 0.0 { f64::NEG_INFINITY } else { 20.0 * x.log10() };
    // NaN (an infinite point over an infinite or empty range) is silence, never a value the lane stores.
    if db.is_nan() { MIN_DB } else { db.clamp(MIN_DB, 6.0) }
}
fn to_pan(v: f64, unit: Option<&str>, el: &El) -> f64 {
    let u = unit.or(el.a("unit"));
    let (mut lo, mut hi) = (el.n("min"), el.n("max"));
    if u == Some("normalized") { lo = Some(0.0); hi = Some(1.0); }
    else if u == Some("percent") && (lo.is_none() || hi.is_none()) { lo = Some(-100.0); hi = Some(100.0); }
    let (lo, hi) = match (lo, hi) { (Some(l), Some(h)) if h > l => (l, h), _ => (-1.0, 1.0) };
    let p = ((v - lo) / (hi - lo)) * 2.0 - 1.0;
    if p.is_nan() { 0.0 } else { p.clamp(-1.0, 1.0) }
}
fn to_norm(v: f64, unit: Option<&str>, el: &El) -> f64 {
    if el.name == "BoolParameter" { return if v >= 0.5 { 1.0 } else { 0.0 }; }
    if el.name == "EnumParameter" { let n = el.n("count").unwrap_or(2.0); return if n > 1.0 { (v.round() / (n - 1.0)).clamp(0.0, 1.0) } else { 0.0 }; }
    if unit.or(el.a("unit")) == Some("normalized") { return v.clamp(0.0, 1.0); }
    let (lo, hi) = (el.n("min").unwrap_or(0.0), el.n("max").unwrap_or(1.0));
    let n = if hi > lo { (v - lo) / (hi - lo) } else { 0.0 };
    if n.is_nan() { 0.0 } else { n.clamp(0.0, 1.0) }
}

// ---------- Plug-in settings ----------

/// A VST3 class id as written: 32 upper-case hex digits.
pub(crate) fn vst3_uid(s: &str) -> Option<String> {
    let hex: String = s.chars().filter(|c| !matches!(c, '{' | '}' | '-') && !c.is_whitespace()).collect::<String>().to_uppercase();
    (hex.len() == 32 && hex.chars().all(|c| c.is_ascii_hexdigit())).then_some(hex)
}
/// A .vstpreset's class id and the bridge's DBV3 blob (size + component state, size + controller state).
fn vst_preset(b: &[u8]) -> Option<(Option<String>, Vec<u8>)> {
    if b.len() < 48 || &b[..4] != b"VST3" { return None; }
    let uid = std::str::from_utf8(&b[8..40]).ok().and_then(vst3_uid);
    let rd = |o: usize| -> Option<i64> { Some(i64::from_le_bytes(b.get(o..o + 8)?.try_into().ok()?)) };
    let list = rd(40)? as usize;
    if list < 48 || list + 8 > b.len() || &b[list..list + 4] != b"List" { return None; }
    let count = i32::from_le_bytes(b[list + 4..list + 8].try_into().ok()?).max(0) as usize;
    let mut chunks: HashMap<[u8; 4], &[u8]> = HashMap::new();
    let mut at = list + 8;
    for _ in 0..count {
        if at + 20 > b.len() { break; }
        let id: [u8; 4] = b[at..at + 4].try_into().ok()?;
        let (off, size) = (rd(at + 4)?, rd(at + 12)?);
        if off >= 0 && size >= 0 && (off + size) as usize <= b.len() { chunks.insert(id, &b[off as usize..(off + size) as usize]); }
        at += 20;
    }
    let comp = *chunks.get(b"Comp")?;
    let ctrl: &[u8] = chunks.get(b"Cont").copied().unwrap_or(&[]);
    let mut out = b"DBV3".to_vec();
    out.extend((comp.len() as u32).to_le_bytes()); out.extend(comp);
    out.extend((ctrl.len() as u32).to_le_bytes()); out.extend(ctrl);
    Some((uid, out))
}
pub(crate) fn fourcc(n: u32) -> String { String::from_utf8_lossy(&n.to_be_bytes()).to_string() }
pub(crate) fn is_code(s: &str) -> bool { s.len() == 4 && s.bytes().all(|c| (0x20..0x7f).contains(&c)) }
/// An AU id from three four-character codes or their numbers.
fn au_id_from(text: &str) -> Option<String> {
    let parts: Vec<&str> = text.split(|c: char| matches!(c, ':' | ',' | ';') || c.is_whitespace()).filter(|s| !s.is_empty()).collect();
    if parts.len() != 3 { return None; }
    let codes: Vec<String> = parts.iter().map(|p| if p.chars().all(|c| c.is_ascii_digit()) { p.parse::<u32>().map(fourcc).unwrap_or_default() } else { p.to_string() }).collect();
    codes.iter().all(|c| is_code(c)).then(|| format!("AU:{}", codes.join(":")))
}
/// The AU id inside an XML .aupreset (keys type, subtype, manufacturer).
pub(crate) fn au_preset_id(b: &[u8]) -> Option<String> {
    let text = std::str::from_utf8(b).ok()?;
    if !text.trim_start().starts_with('<') { return None; }
    let doc = roxmltree::Document::parse_with_options(text, roxmltree::ParsingOptions { allow_dtd: true, ..Default::default() }).ok()?;
    let dict = doc.descendants().find(|n| n.is_element() && n.tag_name().name() == "dict")?;
    let items: Vec<_> = dict.children().filter(|c| c.is_element()).collect();
    let mut vals: HashMap<String, String> = HashMap::new();
    for w in items.windows(2) { if w[0].tag_name().name() == "key" && w[1].tag_name().name() == "integer" { vals.insert(w[0].text().unwrap_or("").trim().to_string(), w[1].text().unwrap_or("").trim().to_string()); } }
    let codes: Option<Vec<String>> = ["type", "subtype", "manufacturer"].iter().map(|k| vals.get(*k)?.parse::<i64>().ok().map(|n| fourcc(n as u32))).collect();
    let codes = codes?;
    codes.iter().all(|c| is_code(c)).then(|| format!("AU:{}", codes.join(":")))
}

/// Reads a project.xml (`project`) into a plan. `have` tells which paths are inside the file, `read` gives their bytes.
pub fn build_plan(project: &El, have: &dyn Fn(&str) -> bool, read: &dyn Fn(&str) -> Option<Vec<u8>>) -> Plan {
    let mut changed: Vec<String> = vec![];
    let mut skipped: Vec<String> = vec![];
    let mut by_id: HashMap<&str, &El> = HashMap::new();
    fn index<'a>(el: &'a El, m: &mut HashMap<&'a str, &'a El>) { if let Some(i) = el.a("id") { m.insert(i, el); } for c in &el.children { index(c, m); } }
    index(project, &mut by_id);

    let app = project.kid("Application").map(|a| format!("{} {}", a.a("name").unwrap_or(""), a.a("version").unwrap_or("")).trim().to_string()).unwrap_or_default();

    // ----- Tempo and time signature -----
    let transport = project.kid("Transport");
    let base_bpm = transport.and_then(|t| t.kid("Tempo")).and_then(|t| t.n("value")).unwrap_or(120.0);
    let ts = transport.and_then(|t| t.kid("TimeSignature"));
    let mut sig = (ts.and_then(|t| t.n("numerator")).unwrap_or(4.0).round() as i64, ts.and_then(|t| t.n("denominator")).unwrap_or(4.0).round() as i64);
    if !(1..=32).contains(&sig.0) || ![1, 2, 4, 8, 16, 32].contains(&sig.1) { sig = (4, 4); }
    let arrangement = project.kid("Arrangement");
    let lanes = arrangement.and_then(|a| a.kid("Lanes"));
    let arr_unit = lanes.and_then(|l| unit_of(l.a("timeUnit"))).unwrap_or(Unit::Beats);
    let tempo_auto = arrangement.and_then(|a| a.kid("TempoAutomation"));
    let mut tempo_pts: Vec<(f64, f64, bool)> = vec![];
    if let Some(ta) = tempo_auto {
        let u = unit_of(ta.a("timeUnit")).unwrap_or(arr_unit);
        let (mut last_sec, mut last_beat, mut last_bpm, mut last_linear) = (0.0, 0.0, base_bpm, false);
        let mut pts: Vec<(f64, f64, bool)> = ta.kids("RealPoint").filter_map(|p| Some((p.n("time")?, p.n("value").filter(|v| *v > 0.0)?, p.a("interpolation") == Some("linear")))).collect();
        pts.sort_by(|a, b| a.0.total_cmp(&b.0));
        for (t, v, linear) in pts {
            let dt = t - last_sec;
            let beat = if u == Unit::Beats { t } else if last_linear && last_bpm != v { last_beat + dt * (v - last_bpm) / (60.0 * (v / last_bpm).ln()) } else { last_beat + dt * last_bpm / 60.0 };
            tempo_pts.push((beat, v, linear));
            (last_sec, last_beat, last_bpm, last_linear) = (t, beat, v, linear);
        }
    }
    let tempo = Rc::new(Tempo::new(base_bpm, &tempo_pts));
    let bpm = tempo.first().clamp(20.0, 999.0);
    let mut sigs: Vec<(f64, u32, u32)> = vec![];
    if let Some(sa) = arrangement.and_then(|a| a.kid("TimeSignatureAutomation")) {
        let u = unit_of(sa.a("timeUnit")).unwrap_or(arr_unit);
        for p in sa.kids("TimeSignaturePoint") {
            let (Some(t), n, d) = (p.n("time"), p.n("numerator").unwrap_or(0.0).round() as i64, p.n("denominator").unwrap_or(0.0).round() as i64) else { continue };
            if !(1..=32).contains(&n) || ![1, 2, 4, 8, 16, 32].contains(&d) { continue; }
            sigs.push((if u == Unit::Beats { t } else { tempo.beat(t) }, n as u32, d as u32));
        }
        sigs.sort_by(|a, b| a.0.total_cmp(&b.0));
    }

    // ----- Structure -----
    let mut rd = Reader { by_id, tempo: tempo.clone(), arr_unit, infos: vec![], by_track: HashMap::new(), by_channel: HashMap::new(), params: HashMap::new(),
        tallies: HashMap::new(), missing: BTreeSet::new(), warped: vec![], launcher: 0, sink: vec![], sink_midi: vec![], have };
    fn walk_structure<'a>(rd: &mut Reader<'a>, parent: Option<&'a El>, up: Option<usize>) {
        let Some(parent) = parent else { return };
        for el in &parent.children {
            if el.name != "Track" && (el.name != "Channel" || up.is_some()) { continue; }
            let channel = if el.name == "Channel" { Some(el) } else { el.kid("Channel") };
            let has_kids = el.name == "Track" && el.kids("Track").next().is_some();
            let role = channel.and_then(|c| c.a("role")).unwrap_or("regular").to_string();
            let name: String = el.a("name").or(channel.and_then(|c| c.a("name"))).unwrap_or("Track").chars().take(64).collect();
            let idx = rd.infos.len();
            rd.infos.push(Info { el, channel, group: has_kids || role == "submix", role, name, parent: up });
            if let Some(ch) = channel {
                if let Some(i) = ch.a("id") { rd.by_channel.insert(i.to_string(), idx); }
                for (n, k) in [("Volume", Kind::Vol), ("Pan", Kind::Pan), ("Mute", Kind::Mute)] {
                    if let Some(e) = ch.kid(n) { if let Some(i) = e.a("id") { rd.params.insert(i.to_string(), Param { el: e, channel: ch, kind: k, device: None }); } }
                }
                let sends_of = ch.kid("Sends").unwrap_or(ch);
                for s in sends_of.kids("Send") { for c in &s.children { if let Some(i) = c.a("id") { rd.params.insert(i.to_string(), Param { el: c, channel: ch, kind: Kind::Send, device: None }); } } }
                for d in devices(ch) {
                    if let Some(ps) = d.kid("Parameters") { for c in &ps.children { if let Some(i) = c.a("id") { rd.params.insert(i.to_string(), Param { el: c, channel: ch, kind: Kind::Fx, device: Some(d) }); } } }
                    for c in d.kids("Enabled") { if let Some(i) = c.a("id") { rd.params.insert(i.to_string(), Param { el: c, channel: ch, kind: Kind::Other, device: Some(d) }); } }
                }
            }
            if has_kids { walk_structure(rd, Some(el), Some(idx)); }
        }
    }
    walk_structure(&mut rd, project.kid("Structure"), None);
    for (i, inf) in rd.infos.iter().enumerate() { if let Some(id) = inf.el.a("id") { rd.by_track.insert(id.to_string(), i); } }

    // ----- Arrangement -----
    let t2 = tempo.clone();
    let root = Ctx { track: None, unit: arr_unit, abs: Rc::new({ let t = t2.clone(); move |x, u| if u == Unit::Beats { t.sec(x) } else { x } }),
        inv: Rc::new({ let t = t2.clone(); move |a, u| if u == Unit::Beats { t.beat(a) } else { a } }),
        from: f64::NEG_INFINITY, to: f64::INFINITY, breaks: Rc::new(tempo.breaks()), fades: Rc::new(vec![]), in_clip: false, name: String::new(), sink: false };
    if tempo.coarse.get() { changed.push(format!("The file's tempo ramps are very long, so they're followed at up to 20,000 points; clips on a steep ramp may sit a little off.")); }
    if let Some(l) = lanes { rd.walk(l, &root); }
    if let Some(a) = arrangement { for c in &a.children { if c.name != "Lanes" && c.name != "Markers" && c.name != "TempoAutomation" && c.name != "TimeSignatureAutomation" && CONTENT.contains(&c.name.as_str()) { rd.walk(c, &root); } } }

    // ----- Session View: each scene's clip slots -----
    let mut scene_names: Vec<String> = vec![];
    let mut slots_of: HashMap<usize, Vec<PlanSlot>> = HashMap::new();
    let mut slots_left = 0;
    let scenes_el = project.kid("Scenes").unwrap_or(project);
    for sc in scenes_el.kids("Scene") {
        if scene_names.len() >= MAX_SCENES { slots_left += 1; continue; }
        scene_names.push(sc.a("name").unwrap_or("").chars().take(64).collect());
        let scene = scene_names.len() - 1;
        let mut found: Vec<(&El, Option<String>, Unit)> = vec![];
        fn find<'a>(el: &'a El, track: Option<String>, unit: Unit, out: &mut Vec<(&'a El, Option<String>, Unit)>) {
            let tr = el.a("track").map(str::to_string).or(track);
            let u = unit_of(el.a("timeUnit")).unwrap_or(unit);
            if el.name == "Clip" { out.push((el, tr, u)); return; }
            for c in &el.children { if c.name == "Clip" || CONTENT.contains(&c.name.as_str()) { find(c, tr.clone(), u, out); } }
        }
        find(sc, None, arr_unit, &mut found);
        let mut seen: BTreeSet<usize> = BTreeSet::new();
        for (clip_el, track, unit) in found {
            let Some(info) = rd.info_of(track.as_deref()) else { continue };
            if seen.contains(&info) { continue; }
            let mut a = attrs_of(clip_el);
            let looped = matches!((a.loop_start, a.loop_end), (Some(s), Some(e)) if e > s);
            let (orig_dur, orig_stop, ls, le, cunit) = (a.duration, a.play_stop, a.loop_start, a.loop_end, a.content_unit);
            a.time = 0.0; a.loop_start = None; a.loop_end = None;
            a.duration = if !looped && orig_stop.is_none() { orig_dur } else { None };
            if looped { a.play_start = ls.unwrap(); a.play_stop = le; }
            rd.sink.clear(); rd.sink_midi.clear();
            let ctx = Ctx { track: track.clone(), unit, sink: true, ..root.clone() };
            rd.clip(clip_el, &a, &ctx);
            let list = std::mem::take(&mut rd.sink);
            if let Some(mut m) = std::mem::take(&mut rd.sink_midi).into_iter().next() {
                m.start = 0.0;
                seen.insert(info);
                slots_of.entry(info).or_default().push(PlanSlot { scene, looped, midi: Some(m), ..Default::default() });
                continue;
            }
            let Some(mut c) = list.into_iter().find(|x| x.start < 0.001) else { continue };
            c.start = 0.0;
            let secs = |v: Option<f64>, u: Unit| match v { Some(v) if v > 0.0 => Some(if u == Unit::Beats { tempo.sec(v) - tempo.sec(0.0) } else { v }), _ => None };
            let len = if looped { secs(Some(le.unwrap() - ls.unwrap()), cunit.unwrap_or(unit)) } else { secs(orig_dur, unit) }.unwrap_or(c.length);
            seen.insert(info);
            slots_of.entry(info).or_default().push(PlanSlot { scene, clip: c, looped, len: len.min(3600.0), midi: None });
        }
    }
    if slots_left > 0 { skipped.push(format!("{} past the first {MAX_SCENES}", plural(slots_left, "scene"))); }

    // ----- Markers -----
    let mut markers: Vec<(f64, String)> = vec![];
    if let Some(mk) = arrangement.and_then(|a| a.kid("Markers")) {
        let u = unit_of(mk.a("timeUnit")).unwrap_or(arr_unit);
        for m in mk.kids("Marker") { if let Some(t) = m.n("time") { let s = (root.abs)(t, u); if s.is_finite() { markers.push((s, m.a("name").unwrap_or("").chars().take(64).collect())); } } }
    }

    // ----- Values -----
    let vol_of = |ch: Option<&El>| ch.and_then(|c| c.kid("Volume")).and_then(|e| Some(to_db(e.n("value")?, None, e))).unwrap_or(0.0);
    let pan_of = |ch: Option<&El>| ch.and_then(|c| c.kid("Pan")).and_then(|e| Some(to_pan(e.n("value")?, None, e))).unwrap_or(0.0);
    let mute_of = |ch: Option<&El>| xs_bool(ch.and_then(|c| c.kid("Mute")).and_then(|m| m.a("value"))) == Some(true);

    // ----- Plug-ins -----
    let mut slot_of: HashMap<*const El, String> = HashMap::new();
    let mut slot_n = 0usize;
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64);
    let new_key = |n: &mut usize| { *n += 1; format!("dp{stamp:x}{:x}", *n) };
    let plugins = |info_name: &str, channel: Option<&El>, midi: bool, changed: &mut Vec<String>, skipped: &mut Vec<String>, slot_of: &mut HashMap<*const El, String>, slot_n: &mut usize| -> Vec<PlanFx> {
        let mut out = vec![];
        let mut left: Vec<String> = vec![];
        for d in channel.map(devices).unwrap_or_default() {
            let name: String = d.a("deviceName").or(d.a("name")).unwrap_or(&d.name).chars().take(64).collect();
            let role = d.a("deviceRole").unwrap_or("audioFX");
            if BUILTIN_TAGS.contains(&d.name.as_str()) { left.push(name); continue; }
            if !PLUGIN_TAGS.contains(&d.name.as_str()) { continue; }
            let inst = midi && role == "instrument" && !out.iter().any(|f: &PlanFx| f.inst);
            if role != "audioFX" && !inst { left.push(format!("{name} ({})", if role == "instrument" { "instrument" } else { "MIDI effect" })); continue; }
            let bytes = d.kid("State").and_then(|s| s.a("path")).and_then(|p| { let p = norm_path(p); if have(&p) { read(&p) } else { None } });
            let (plugin, format, state): (Option<String>, &str, Option<Vec<u8>>) = match d.name.as_str() {
                "Vst3Plugin" => {
                    let preset = bytes.as_deref().and_then(vst_preset);
                    if bytes.is_some() && preset.is_none() { changed.push(format!("{info_name}: the settings of {name} weren't readable; it loads with its defaults.")); }
                    let uid = preset.as_ref().and_then(|p| p.0.clone()).or_else(|| vst3_uid(d.a("deviceID").unwrap_or("")));
                    (uid.map(|u| format!("VST3:{u}")), "VST3", preset.map(|p| p.1))
                }
                "AuPlugin" => (bytes.as_deref().and_then(au_preset_id).or_else(|| au_id_from(d.a("deviceID").unwrap_or(""))), "AU", bytes),
                other => {
                    let f = if other == "ClapPlugin" { "CLAP" } else { "VST2" };
                    let id = d.a("deviceID").filter(|x| !x.is_empty()).map(|x| format!("{f}:{x}"));
                    if id.is_some() && f == "VST2" { changed.push(format!("{info_name}: {name} is a VST2 plug-in. It's kept with its settings but Togeda doesn't run VST2.")); }
                    (id, f, bytes)
                }
            };
            let Some(plugin) = plugin else { left.push(format!("{name} (no plug-in id)")); continue };
            let mut b64 = state.as_ref().map(|s| base64::engine::general_purpose::STANDARD.encode(s));
            if b64.as_ref().is_some_and(|b| b.len() > MAX_STATE) {
                changed.push(format!("{info_name}: the settings of {name} are too large to keep ({} KB); it loads with its defaults.", state.as_ref().map_or(0, |s| s.len() / 1024)));
                b64 = None;
            }
            let key = new_key(slot_n);
            slot_of.insert(d as *const El, key.clone());
            let mut params = BTreeMap::new();
            if b64.is_none() {
                for q in d.kid("Parameters").map(|p| p.children.iter()).into_iter().flatten() {
                    let Some(id) = q.a("parameterID").filter(|i| i.parse::<i64>().is_ok()) else { continue };
                    let raw = if q.name == "BoolParameter" { xs_bool(q.a("value")).map(|b| if b { 1.0 } else { 0.0 }) } else { q.n("value") };
                    if let Some(r) = raw { params.insert(id.to_string(), to_norm(r, None, q)); }
                }
            }
            out.push(PlanFx { key, plugin, name, vendor: d.a("deviceVendor").unwrap_or("").chars().take(64).collect(), format: format.into(), bypass: device_off(d), state: b64, params, inst });
        }
        if !left.is_empty() { skipped.push(format!("{info_name}: {} (built-in devices and instruments from the other DAW can't be imported)", left.join(", "))); }
        out
    };

    // ----- Automation lanes for one channel -----
    let lanes_for = |rd: &Reader, name: &str, raw: &[RawAuto], main: bool, slot_of: &HashMap<*const El, String>, changed: &mut Vec<String>, skipped: &mut Vec<String>| -> Vec<PlanAuto> {
        let mut out = vec![];
        let mut dropped: BTreeSet<&str> = BTreeSet::new();
        for r in raw {
            let Some(p) = rd.params.get(&r.param) else { continue };
            let u = r.unit.as_deref();
            let lane = match p.kind {
                Kind::Vol => Some(PlanAuto { target: "vol".into(), name: "Volume".into(), points: r.points.iter().map(|q| (q.0, to_db(q.1, u, p.el), q.2)).collect() }),
                Kind::Pan if !main => Some(PlanAuto { target: "pan".into(), name: "Pan".into(), points: r.points.iter().map(|q| (q.0, to_pan(q.1, u, p.el), q.2)).collect() }),
                Kind::Fx if p.device.is_some_and(|d| slot_of.contains_key(&(d as *const El))) && p.el.a("parameterID").is_some() => Some(PlanAuto {
                    target: format!("fx:{}:{}", slot_of[&(p.device.unwrap() as *const El)], p.el.a("parameterID").unwrap()),
                    name: p.el.a("name").map(str::to_string).unwrap_or_else(|| format!("Parameter {}", p.el.a("parameterID").unwrap())).chars().take(64).collect(),
                    points: r.points.iter().map(|q| (q.0, to_norm(q.1, u, p.el), q.2)).collect() }),
                k => { dropped.insert(match k { Kind::Mute => "mute", Kind::Send => "send levels", Kind::Fx => "device parameters", Kind::Pan => "pan", Kind::Vol => "volume", Kind::Other => "other" }); None }
            };
            let Some(mut lane) = lane else { continue };
            if lane.points.len() > MAX_POINTS {
                let step = lane.points.len().div_ceil(MAX_POINTS);
                let last = lane.points.len() - 1;
                lane.points = lane.points.iter().enumerate().filter(|(i, _)| i % step == 0 || *i == last).map(|(_, p)| *p).collect();
                changed.push(format!("{name}: {} automation thinned to {} points (limit {MAX_POINTS}).", lane.name, lane.points.len()));
            }
            out.push(lane);
        }
        if !dropped.is_empty() { skipped.push(format!("{name}: automation of {}", dropped.into_iter().collect::<Vec<_>>().join(", "))); }
        out
    };

    // ----- Tracks -----
    let mut tracks: Vec<PlanTrack> = vec![];
    let mut main = PlanMain::default();
    let mut return_key: HashMap<String, String> = HashMap::new();
    let mut plan_of: HashMap<usize, usize> = HashMap::new();
    let mut midi: Vec<String> = vec![];
    let mut returns = 0;
    let empty_tally = Tally::default();
    for i in 0..rd.infos.len() {
        let (el, channel, role, name, group, _) = { let n = &rd.infos[i]; (n.el, n.channel, n.role.clone(), n.name.clone(), n.group, n.parent) };
        let raw: Vec<RawAuto> = rd.tallies.get(&i).map(|t| t.auto.iter().map(|a| RawAuto { param: a.param.clone(), unit: a.unit.clone(), points: a.points.clone() }).collect()).unwrap_or_default();
        if role == "master" {
            main.volume_db = vol_of(channel);
            main.fx = plugins("Main", channel, false, &mut changed, &mut skipped, &mut slot_of, &mut slot_n);
            main.auto = lanes_for(&rd, "Main", &raw, true, &slot_of, &mut changed, &mut skipped);
            if pan_of(channel) != 0.0 { changed.push("Main pan was left out (Main has no pan).".into()); }
            continue;
        }
        if role == "vca" { skipped.push(format!("{name}: VCA fader")); continue; }
        let is_return = role == "effect";
        let is_group = group && !is_return;
        let nested = is_group && rd.infos.iter().any(|x| x.parent == Some(i));
        if is_group && !nested {
            let n = rd.infos.iter().filter(|x| x.channel.and_then(|c| c.a("destination")).is_some() && x.channel.and_then(|c| c.a("destination")) == channel.and_then(|c| c.a("id"))).count();
            changed.push(format!("Group “{name}” comes in as a track that its {} play into (their Output), with its volume, pan, plug-ins and automation.", plural(n, "track")));
        }
        let t = rd.tallies.get(&i).unwrap_or(&empty_tally);
        let audio_clips = if nested { vec![] } else { t.audio.clone() };
        if nested && !t.audio.is_empty() { skipped.push(format!("{name}: {} on a group track", plural(t.audio.len(), "clip"))); }
        let content = el.a("contentType").unwrap_or("");
        // A track of notes is a MIDI track with its clips and its instrument plug-in.
        // A track whose scene slots are all MIDI clips is a MIDI track too.
        let audio_slots = slots_of.get(&i).is_some_and(|s| s.iter().any(|x| x.midi.is_none()));
        let is_midi = !is_return && !is_group && audio_clips.is_empty() && !audio_slots && (slots_of.contains_key(&i) || t.notes > 0 || (!content.is_empty() && !content.contains("audio")));
        let midi_clips = if is_midi { t.midi.clone() } else { vec![] };
        if is_midi && t.notes > 0 && midi_clips.is_empty() { midi.push(format!("{name} ({})", plural(t.notes, "note"))); }
        if is_return && returns >= MAX_RETURNS { skipped.push(format!("{name}: return track (up to {MAX_RETURNS} returns)")); continue; }
        let key = new_key(&mut slot_n);
        let fx = plugins(&name, channel, is_midi, &mut changed, &mut skipped, &mut slot_of, &mut slot_n);
        let auto = lanes_for(&rd, &name, &raw, false, &slot_of, &mut changed, &mut skipped);
        let t = rd.tallies.get(&i).unwrap_or(&empty_tally);
        let plan = PlanTrack { key: key.clone(), is_return, name: name.clone(), color: el.a("color").or(channel.and_then(|c| c.a("color"))).map(str::to_string),
            volume_db: vol_of(channel).clamp(MIN_DB, 6.0), pan: pan_of(channel), mute: mute_of(channel), fx, clips: if is_return { vec![] } else { audio_clips.clone() }, auto, sends: vec![],
            out: None, group: nested, parent: None, slots: if is_return || nested { vec![] } else { slots_of.get(&i).cloned().unwrap_or_default() }, midi: is_midi, midi_clips, ..Default::default() };
        if is_return {
            returns += 1;
            if let Some(id) = channel.and_then(|c| c.a("id")) { return_key.insert(id.to_string(), key); }
            if !audio_clips.is_empty() { skipped.push(format!("{name}: {} on a return track", plural(audio_clips.len(), "clip"))); }
            if let Some(s) = slots_of.get(&i).filter(|s| !s.is_empty()) { skipped.push(format!("{name}: {} on a return track", plural(s.len(), "Session View clip"))); }
        }
        if t.notes > 0 && !audio_clips.is_empty() { skipped.push(format!("{name}: {}", plural(t.notes, "MIDI note"))); }
        if t.clip_auto > 0 { skipped.push(format!("{name}: {}", plural(t.clip_auto, "clip automation lane"))); }
        if t.video > 0 { skipped.push(format!("{name}: video")); }
        if t.disabled > 0 { skipped.push(format!("{name}: {}", plural(t.disabled, "disabled clip"))); }
        plan_of.insert(i, tracks.len());
        tracks.push(plan);
    }
    // Sends, once every return has its key.
    for i in 0..rd.infos.len() {
        let (Some(&pi), Some(ch)) = (plan_of.get(&i), rd.infos[i].channel) else { continue };
        for s in ch.kid("Sends").unwrap_or(ch).kids("Send") {
            if xs_bool(s.kid("Enable").and_then(|e| e.a("value"))) == Some(false) { continue; }
            let Some(to) = s.a("destination").and_then(|d| return_key.get(d)) else { continue };
            let Some(vol) = s.kid("Volume") else { continue };
            let Some(v) = vol.n("value") else { continue };
            let db = to_db(v, None, vol);
            if db <= MIN_DB { continue; }
            tracks[pi].sends.push(PlanSend { to: to.clone(), db, pre: s.a("type") == Some("pre") });
        }
    }
    // Audio To: the track or return a channel's destination names (past any left out, such as a VCA); with no destination,
    // a track inside a group plays into the group.
    for i in 0..rd.infos.len() {
        let Some(&pi) = plan_of.get(&i) else { continue };
        if tracks[pi].is_return { continue; }
        let mut up = rd.infos[i].parent;
        while let Some(u) = up { if plan_of.contains_key(&u) { break; } up = rd.infos[u].parent; }
        let home = up.filter(|u| rd.infos[*u].role != "master").and_then(|u| plan_of.get(&u).copied());
        let home_group = home.is_some_and(|h| tracks[h].group);
        if home_group { tracks[pi].parent = Some(tracks[home.unwrap()].key.clone()); }
        let mut dest = rd.infos[i].channel.and_then(|c| c.a("destination")).map(str::to_string);
        if dest.is_none() { if let Some(h) = home { if !home_group { tracks[pi].out = Some(tracks[h].key.clone()); } } continue; }
        for _ in 0..32 {
            let Some(d) = dest.as_deref().and_then(|d| rd.by_channel.get(d)).copied() else { break };
            if rd.infos[d].role == "master" { break; }
            if let Some(&target) = plan_of.get(&d) {
                if target != pi { if Some(target) != home || !home_group { tracks[pi].out = Some(tracks[target].key.clone()); } break; }
            }
            dest = rd.infos[d].channel.and_then(|c| c.a("destination")).map(str::to_string);
        }
    }

    if tracks.iter().any(|t| !t.auto.is_empty()) || !main.auto.is_empty() { changed.push("Automation is kept with the project but doesn't play back yet.".into()); }
    if !midi.is_empty() { skipped.push(format!("MIDI notes outside a clip's time: {}", midi.join("; "))); }
    if !rd.missing.is_empty() { skipped.push(format!("Audio stored outside the file: {}. Export again with “Include audio”, or import those files separately.", rd.missing.iter().map(|m| m.rsplit(['/', '\\']).next().unwrap_or(m).to_string()).collect::<Vec<_>>().join(", "))); }
    if rd.launcher > 0 { skipped.push(format!("{} outside a scene", plural(rd.launcher, "clip slot"))); }
    let mut warped_by: Vec<(String, Vec<f64>)> = vec![];
    for (inf, r) in &rd.warped {
        let n = inf.map(|i| rd.infos[i].name.clone()).unwrap_or_else(|| "Track".into());
        match warped_by.iter_mut().find(|w| w.0 == n) { Some(w) => w.1.push(*r), None => warped_by.push((n, vec![*r])) }
    }
    for (n, rs) in warped_by {
        let pct: Vec<i64> = rs.iter().map(|r| (100.0 * r).round() as i64).collect();
        let (lo, hi) = (*pct.iter().min().unwrap(), *pct.iter().max().unwrap());
        let one = rs.len() == 1;
        changed.push(format!("{n}: {} at {} speed {} in warped with {} warp markers, so {} tempo changes.", plural(rs.len(), "stretched clip"),
            if lo == hi { format!("{lo}%") } else { format!("{lo}-{hi}%") }, if one { "comes" } else { "come" }, if one { "its" } else { "their" }, if one { "it follows" } else { "they follow" }));
    }
    let _ = rd.arr_unit;
    // Bad values left out, as the page's checks did.
    for t in tracks.iter_mut() {
        let before = t.clips.len();
        t.clips.retain(|c| c.length > 0.0 && c.length <= 86400.0 && c.start.is_finite() && c.start.abs() <= 86400.0 && c.offset.is_finite() && c.fade_in.is_finite() && c.fade_out.is_finite());
        if t.clips.len() < before { skipped.push(format!("{}: {} with times out of range", t.name, plural(before - t.clips.len(), "clip"))); }
    }
    let tempo_out: Vec<(f64, f64, bool)> = if tempo.constant() { vec![] } else { tempo.points().into_iter().filter(|p| (10.0..=1000.0).contains(&p.1)).collect() };
    Plan { app, bpm, sig: (sig.0 as u32, sig.1 as u32), tempo: tempo_out, sigs, tracks, main, markers, scenes: scene_names, changed, skipped, grooves: vec![] }
}

#[cfg(test)]
mod finite_tests {
    use super::*;
    fn param(unit: &str, min: &str, max: &str) -> El {
        let attrs = [("unit", unit), ("min", min), ("max", max)].into_iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
        El { name: "RealParameter".into(), attrs, children: vec![], text: String::new() }
    }

    #[test]
    fn an_infinite_point_over_an_infinite_or_empty_range_reads_as_a_finite_value() {
        for v in [f64::INFINITY, f64::NEG_INFINITY, 0.0] {
            for (min, max) in [("-inf", "6"), ("0", "0"), ("-inf", "inf")] {
                let el = param("decibel", min, max);
                assert!(to_db(v, Some("normalized"), &el).is_finite(), "to_db({v}) over {min}..{max}");
                assert!(to_pan(v, None, &param("linear", min, max)).is_finite(), "to_pan({v}) over {min}..{max}");
                assert!(to_norm(v, None, &param("linear", min, max)).is_finite(), "to_norm({v}) over {min}..{max}");
            }
        }
    }
}
