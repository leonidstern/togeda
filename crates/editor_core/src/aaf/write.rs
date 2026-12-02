//! Writes a sequence as an AAF file for Pro Tools, Media Composer, Premiere Pro and Resolve, with its audio embedded
//! (web aaf/write.ts). The layout follows what those apps write themselves:
//!   - a top-level CompositionMob: a timecode track at the picture's rate, one audio track per track at the sample
//!     rate (sample accurate, as Resolve writes them), and the markers as an event track (as Media Composer);
//!   - on each audio track a Sequence of Fillers and clips; a clip is a SourceClip into a master clip, several
//!     channels joined by an AudioChannelCombiner (as Pro Tools and Premiere write stereo), its gain (and gain line)
//!     a MonoAudioGain, a muted clip a Selector that selects silence (as Media Composer);
//!   - fades and crossfades as Transitions with a MonoAudioDissolve;
//!   - track volume and pan (and their automation) as operations around the track's Sequence;
//!   - each source a MasterMob with a slot per channel, each channel a file SourceMob over a mono 24-bit WAV kept in
//!     the file (EssenceData), as Pro Tools keeps one file per channel.
//! Positions and lengths are in samples from the sequence's start.
use super::objw::{obj, rat, AafWriter, WObj, V};
use anyhow::Result;
use project::edit::js_round;
fn jr(x: f64) -> i64 { js_round(x) as i64 }

pub struct AafOutSource {
    pub key: String,
    pub name: String,
    pub frames: i64,
    /// One mono WAV per channel (the whole file, header included).
    pub channels: Vec<Vec<u8>>,
}
#[derive(Clone, Debug)]
pub struct Part { pub source: String, pub ch: usize, pub offset: i64 }
#[derive(Clone, Debug)]
pub struct AafOutClip {
    pub name: String,
    pub start: i64,
    pub length: i64,
    /// The audio each channel plays: a source, its channel and the sample in it at `start`.
    pub parts: Vec<Part>,
    pub gain_db: f64,
    /// A gain line: (sample from the clip's start, dB on top of `gain_db`), in order.
    pub gain: Vec<(i64, f64)>,
    pub fade_in: i64, pub fade_out: i64, pub fade_in_lin: bool, pub fade_out_lin: bool,
    /// A crossfade with the clip that ends at this one's start: it runs from `xf` samples before the start (audio of
    /// this clip before `offset`) to `fade_in` after it (the clip before plays on to there). None: a plain fade-in.
    pub xf: Option<i64>,
    pub xf_lin: bool,
    pub mute: bool,
}
pub struct AafOutTrack {
    pub name: String,
    pub volume_db: f64,
    pub pan: f64,
    pub clips: Vec<AafOutClip>,
    /// Volume automation: (sample, dB), in order; -60 and below is off.
    pub volume: Option<Vec<(i64, f64)>>,
    /// Pan automation: (sample, -1..1), in order.
    pub pan_auto: Option<Vec<(i64, f64)>>,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TcOut { pub start: i64, pub fps: f64, pub df: bool }
pub struct AafOut {
    pub name: String,
    pub rate: i64,
    /// The timecode at the sequence's start, in frames at `fps`.
    pub tc: TcOut,
    pub tracks: Vec<AafOutTrack>,
    pub sources: Vec<AafOutSource>,
    pub markers: Vec<(i64, String)>,
    /// For tests: fixed ids and time (year, month, day, hour, minute, second).
    pub seed: Option<u64>,
    pub now: Option<(i32, u8, u8, u8, u8, u8)>,
}

// Definitions (AAF's own AUIDs).
const SOUND: &str = "01030202-0200-0000-060e-2b3404010101";
const TIMECODE: &str = "01030201-0100-0000-060e-2b3404010101";
const DESCRIPTIVE: &str = "01030201-1000-0000-060e-2b3404010101";
const CONTAINER_AAF: &str = "4313b571-d8ba-11d2-809b-006008143e6f";
const CODEC_WAVE: &str = "820f09b1-eb9b-11d2-809f-006008143e6f";
const CLASS_WAVE_DESCRIPTOR: &str = "0d010101-0101-2c00-060e-2b3402060101";
const OP_GAIN: &str = "9d2ea894-0968-11d3-8a38-0050040ef7d2";
const OP_PAN: &str = "9d2ea893-0968-11d3-8a38-0050040ef7d2";
const OP_DISSOLVE: &str = "0c3bea41-fc05-11d2-8a29-0050040ef7d2";
const OP_COMBINER: &str = "6b46dd7a-132d-4856-ab21-8b751d8462ec";
const PARAM_LEVEL: &str = "e4962320-2267-11d3-8a4c-0050040ef7d2";
const PARAM_AMPLITUDE: &str = "e4962321-2267-11d3-8a4c-0050040ef7d2";
const PARAM_PAN: &str = "e4962322-2267-11d3-8a4c-0050040ef7d2";
const INTERP_LINEAR: &str = "5b6c85a4-0ede-11d3-80a9-006008143e6f";
const INTERP_LOG: &str = "15829ec3-1f24-458a-960d-c65bb23c2aa1";
const TYPE_RATIONAL: &str = "03010100-0000-0000-060e-2b3401040101";
const USAGE_TOP_LEVEL: &str = "0d010102-0101-0700-060e-2b3404010101";
const EDIT_PROTOCOL: &str = "0d011201-0100-0000-060e-2b3404010105";
const PRODUCT_ID: &str = "6f2c7a3e-5d1b-4c8e-9a40-0b7e1d2f9c51"; // Togeda's, made up once

/// A small generator for the new ids (they only need to be unlike each other).
struct Rng(u64);
impl Rng {
    fn byte(&mut self) -> u8 {
        self.0 ^= self.0 << 13; self.0 ^= self.0 >> 7; self.0 ^= self.0 << 17;
        (self.0 >> 24) as u8
    }
}

fn amp(db: f64) -> f64 { if db <= -60.0 { 0.0 } else { 10f64.powf(db / 20.0).min(21.0) } }
/// A number as an indirect Rational (parameter values).
fn rational(v: f64) -> V {
    let den: i32 = 100_000_000;
    let mut b = (jr(v * den as f64) as i32).to_le_bytes().to_vec();
    b.extend(den.to_le_bytes());
    V::Ind(TYPE_RATIONAL.into(), b)
}
/// A frame rate as AAF writes it: 30000/1001 for 29.97.
fn fps_rational(fps: f64) -> (i64, i64) {
    if (fps - fps.round()).abs() < 1e-6 { (fps.round() as i64, 1) } else { ((fps * 1001.0).round() as i64, 1001) }
}
fn timestamp(d: (i32, u8, u8, u8, u8, u8)) -> V {
    V::Rec(vec![V::Rec(vec![V::I(d.0 as i128), V::I(d.1 as i128), V::I(d.2 as i128)]),
        V::Rec(vec![V::I(d.3 as i128), V::I(d.4 as i128), V::I(d.5 as i128), V::I(0)])])
}
/// The date and time now (UTC) from the clock.
pub fn now_utc() -> (i32, u8, u8, u8, u8, u8) {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
    let (days, rem) = (secs.div_euclid(86400), secs.rem_euclid(86400));
    // Civil date from days since 1970-01-01 (Howard Hinnant's algorithm).
    let z = days + 719468;
    let era = z.div_euclid(146097);
    let doe = z.rem_euclid(146097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + if m <= 2 { 1 } else { 0 };
    (y as i32, m as u8, d as u8, (rem / 3600) as u8, (rem % 3600 / 60) as u8, (rem % 60) as u8)
}
/// An AUID string from 16 random bytes (a version 4 UUID).
fn new_auid(r: &mut Rng) -> String {
    let mut b: Vec<u8> = (0..16).map(|_| r.byte()).collect();
    b[6] = (b[6] & 0x0f) | 0x40; b[8] = (b[8] & 0x3f) | 0x80;
    let h: String = b.iter().map(|x| format!("{x:02x}")).collect();
    format!("{}-{}-{}-{}-{}", &h[..8], &h[8..12], &h[12..16], &h[16..20], &h[20..])
}
/// A SMPTE UMID for a mob, as the AAF SDK makes them.
fn new_mob_id(r: &mut Rng) -> Vec<u8> {
    let mut id = vec![0x06, 0x0a, 0x2b, 0x34, 0x01, 0x01, 0x01, 0x01, 0x01, 0x01, 0x0f, 0x00, 0x13, 0x00, 0x00, 0x00];
    id.extend((16..32).map(|_| r.byte()));
    id
}
/// Points of a line in dB, sampled so a straight line in dB stays one in amplitude within a dB.
/// A line of (sample, value) points cut to [0, n]: a point past the end gives way to the line's value at the end, so
/// the curve over the sequence stays as it was (a lane that reaches its last point after the audio ends).
pub(crate) fn line_within(pts: &[(f64, f64)], n: f64) -> Vec<(f64, f64)> {
    let mut out: Vec<(f64, f64)> = vec![];
    for (i, &(f, v)) in pts.iter().enumerate() {
        if f <= n { out.push((f.max(0.0), v)); continue; }
        match i.checked_sub(1).map(|j| pts[j]) {
            Some((pf, pv)) if pf < n => out.push((n, pv + (v - pv) * (n - pf) / (f - pf))),
            Some(_) => {}
            None => out.push((0.0, v)),
        }
        break;
    }
    out
}

fn db_line(pts: &[(f64, f64)], from: f64, to: f64) -> Vec<(f64, f64)> {
    let at = |f: f64| -> f64 {
        if f <= pts[0].0 { return pts[0].1; }
        for i in 1..pts.len() {
            if f < pts[i].0 { return pts[i - 1].1 + ((pts[i].1 - pts[i - 1].1) * (f - pts[i - 1].0)) / (pts[i].0 - pts[i - 1].0); }
        }
        pts[pts.len() - 1].1
    };
    let mut keys = vec![from];
    keys.extend(pts.iter().map(|p| p.0).filter(|f| *f > from && *f < to));
    keys.push(to);
    let mut out = vec![];
    for (i, &f) in keys.iter().enumerate() {
        out.push((f, at(f)));
        let Some(&g) = keys.get(i + 1) else { continue };
        let steps = ((at(g) - at(f)).abs().floor()).min(16.0) as i64;
        for k in 1..steps { let x = f + (g - f) * k as f64 / steps as f64; out.push((x, at(x))); }
    }
    out
}

/// The 44-byte header of a mono 24-bit WAV of `frames` samples (a WAVE descriptor's summary).
fn wav_summary(frames: i64, rate: i64) -> Vec<u8> {
    super::pcm::wav_header((frames * 3) as usize, 1, rate as u32, 24, false)
}

pub fn write_aaf(seq: &AafOut, out: &mut impl std::io::Write) -> Result<()> {
    let mut rnd = Rng(seq.seed.map_or_else(|| std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |d| d.as_nanos() as u64) | 1, |s| s | 1));
    for _ in 0..8 { rnd.byte(); }
    let now = timestamp(seq.now.unwrap_or_else(now_utc));
    let rate = (seq.rate, 1);
    let fps = fps_rational(seq.tc.fps);
    let rate_v = || rat(rate.0, rate.1);

    // ---------- Sources: a master clip per source, a file per channel ----------
    let mut mobs: Vec<WObj> = vec![];
    let mut essence: Vec<WObj> = vec![];
    let mut master_of: std::collections::HashMap<&str, Vec<u8>> = Default::default();
    for s in &seq.sources {
        let n = s.channels.len();
        let suffix = |i: usize| match n { 1 => String::new(), 2 => if i > 0 { ".R".into() } else { ".L".into() }, _ => format!(".A{}", i + 1) };
        let mut files = vec![];
        for (i, wav) in s.channels.iter().enumerate() {
            let id = new_mob_id(&mut rnd);
            let head = if wav.len() >= 44 { wav[..44].to_vec() } else { wav_summary(s.frames, seq.rate) };
            mobs.push(obj("SourceMob", vec![
                ("MobID", V::Bytes(id.clone())), ("Name", format!("{}{}", s.name, suffix(i)).into()), ("LastModified", now.clone()), ("CreationTime", now.clone()),
                ("Slots", vec![obj("TimelineMobSlot", vec![("SlotID", 1.into()), ("PhysicalTrackNumber", 1.into()), ("EditRate", rate_v()), ("Origin", 0.into()),
                    ("Segment", obj("SourceClip", vec![("DataDefinition", SOUND.into()), ("Length", s.frames.into()), ("StartTime", 0.into()),
                        ("SourceID", V::Bytes(vec![0; 32])), ("SourceMobSlotID", 0.into())]).into())])].into()),
                ("EssenceDescription", obj("WAVEDescriptor", vec![("SampleRate", rate_v()), ("Length", s.frames.into()), ("ContainerFormat", CONTAINER_AAF.into()),
                    ("CodecDefinition", CODEC_WAVE.into()), ("Summary", V::Bytes(head))]).into()),
            ]));
            essence.push(obj("EssenceData", vec![("MobID", V::Bytes(id.clone())), ("Data", V::Stream(wav.clone()))]));
            files.push(id);
        }
        let master = new_mob_id(&mut rnd);
        master_of.insert(&s.key, master.clone());
        mobs.push(obj("MasterMob", vec![
            ("MobID", V::Bytes(master)), ("Name", s.name.clone().into()), ("LastModified", now.clone()), ("CreationTime", now.clone()),
            ("Slots", files.into_iter().enumerate().map(|(i, f)| obj("TimelineMobSlot", vec![("SlotID", (i as i64 + 1).into()), ("PhysicalTrackNumber", (i as i64 + 1).into()),
                ("EditRate", rate_v()), ("Origin", 0.into()), ("SlotName", s.name.clone().into()),
                ("Segment", obj("SourceClip", vec![("DataDefinition", SOUND.into()), ("Length", s.frames.into()), ("StartTime", 0.into()),
                    ("SourceID", V::Bytes(f)), ("SourceMobSlotID", 1.into())]).into())])).collect::<Vec<_>>().into()),
        ]));
    }

    // ---------- The sequence ----------
    let len = |n: i64| V::I(n.max(0) as i128);
    let filler = |n: i64| obj("Filler", vec![("DataDefinition", SOUND.into()), ("Length", len(n))]);
    let transition = |n: i64, cut: i64, lin: bool| obj("Transition", vec![("DataDefinition", SOUND.into()), ("Length", len(n)), ("CutPoint", len(cut)),
        ("OperationGroup", obj("OperationGroup", vec![("DataDefinition", SOUND.into()), ("Length", len(n)), ("Operation", OP_DISSOLVE.into()), ("Parameters", vec![
            obj("VaryingValue", vec![("Definition", PARAM_LEVEL.into()), ("Interpolation", (if lin { INTERP_LINEAR } else { INTERP_LOG }).into()), ("PointList", vec![
                obj("ControlPoint", vec![("Time", rat(0, 1)), ("Value", rational(0.0))]), obj("ControlPoint", vec![("Time", rat(1, 1)), ("Value", rational(1.0))])].into())])].into())]).into())]);
    /// A gain or pan operation over `input`: constant, or points (sample in it, value) as a varying value.
    enum Val { Const(f64), Line(Vec<(f64, f64)>) }
    let op = |operation: &str, param: &str, n: i64, input: WObj, value: Val| obj("OperationGroup", vec![
        ("DataDefinition", SOUND.into()), ("Length", len(n)), ("Operation", operation.into()), ("InputSegments", vec![input].into()),
        ("Parameters", vec![match value {
            Val::Const(v) => obj("ConstantValue", vec![("Definition", param.into()), ("Value", rational(v))]),
            Val::Line(pts) => obj("VaryingValue", vec![("Definition", param.into()), ("Interpolation", INTERP_LINEAR.into()), ("PointList", line_within(&pts, n as f64).iter().map(|&(f, v)|
                obj("ControlPoint", vec![("Time", rat(jr(f.clamp(0.0, n as f64) / (n.max(1) as f64) * 1e9), 1_000_000_000)), ("Value", rational(v))])).collect::<Vec<_>>().into())]),
        }].into())]);

    let mut tracks: Vec<(&AafOutTrack, Vec<&AafOutClip>)> = seq.tracks.iter().map(|t| {
        let mut cs: Vec<&AafOutClip> = t.clips.iter().collect();
        cs.sort_by_key(|c| c.start);
        (t, cs)
    }).collect();
    let mut seq_len = 0i64;
    for (_, cs) in &tracks { for c in cs { seq_len = seq_len.max(c.start + c.length + c.fade_out); } }

    let mut slots: Vec<WObj> = vec![];
    let tc_len = jr(seq_len as f64 / seq.rate as f64 * (fps.0 as f64 / fps.1 as f64) + 1.0);
    slots.push(obj("TimelineMobSlot", vec![("SlotID", 1.into()), ("SlotName", "TC1".into()), ("PhysicalTrackNumber", 1.into()), ("EditRate", rat(fps.0, fps.1)), ("Origin", 0.into()),
        ("Segment", obj("Timecode", vec![("DataDefinition", TIMECODE.into()), ("Length", len(tc_len)), ("Start", seq.tc.start.into()),
            ("FPS", (seq.tc.fps.round() as i64).into()), ("Drop", seq.tc.df.into())]).into())]));

    // A clip as it sits on its track from `s` for `n` samples (its crossfade's audio before its start included).
    let clip_segment = |c: &AafOutClip, s: i64, n: i64| -> WObj {
        let back = c.start - s;
        let mut clips: Vec<WObj> = c.parts.iter().map(|p| obj("SourceClip", vec![("DataDefinition", SOUND.into()), ("Length", len(n)), ("StartTime", len(p.offset - back)),
            ("SourceID", V::Bytes(master_of.get(p.source.as_str()).cloned().unwrap_or_else(|| vec![0; 32]))), ("SourceMobSlotID", (p.ch as i64 + 1).into())])).collect();
        let mut seg = if clips.len() == 1 { clips.remove(0) } else {
            obj("OperationGroup", vec![("DataDefinition", SOUND.into()), ("Length", len(n)), ("Operation", OP_COMBINER.into()), ("InputSegments", clips.into())])
        };
        if !c.gain.is_empty() {
            let pts: Vec<(f64, f64)> = c.gain.iter().map(|&(f, d)| ((f + back) as f64, d + c.gain_db)).collect();
            seg = op(OP_GAIN, PARAM_AMPLITUDE, n, seg, Val::Line(db_line(&pts, 0.0, n as f64).into_iter().map(|(f, d)| (f, amp(d))).collect()));
        } else if c.gain_db != 0.0 {
            seg = op(OP_GAIN, PARAM_AMPLITUDE, n, seg, Val::Const(amp(c.gain_db)));
        }
        if c.mute { seg = obj("Selector", vec![("DataDefinition", SOUND.into()), ("Length", len(n)), ("Selected", filler(n).into()), ("Alternates", vec![seg].into())]); }
        seg
    };

    for (ti, (t, cs)) in tracks.drain(..).enumerate() {
        // Each clip's extent on the track: back over its crossfade's start, on to the end of the next one's.
        struct X { s: i64, e: i64, fi: i64, fo: i64, xin: Option<(i64, i64, bool)> }
        let mut xs: Vec<X> = cs.iter().map(|c| X { s: c.start, e: c.start + c.length, fi: c.fade_in, fo: c.fade_out, xin: None }).collect();
        for i in 1..cs.len() {
            // Clips don't overlap: the earlier one stops where the next starts.
            if xs[i - 1].e > cs[i].start { xs[i - 1].e = cs[i].start; }
        }
        for i in 1..cs.len() {
            let c = cs[i];
            let Some(xf) = c.xf else { continue };
            if (xs[i - 1].e - c.start).abs() > 1 { continue; }
            let pre = xf.min(xs[i - 1].e - xs[i - 1].s - xs[i - 1].fi).max(0);
            let post = c.fade_in.min(xs[i].e - xs[i].s - xs[i].fo).max(0);
            if pre + post <= 0 { continue; }
            xs[i].xin = Some((pre, post, c.xf_lin));
            xs[i].s -= pre; xs[i].fi = 0;
            xs[i - 1].e += post; xs[i - 1].fo = 0;
        }
        // Fades fit in their clip.
        for x in xs.iter_mut() {
            let room = x.e - x.s - x.xin.map_or(0, |(a, b, _)| a + b);
            if x.fi + x.fo > room {
                let k = room.max(0) as f64 / (x.fi + x.fo) as f64;
                x.fi = (x.fi as f64 * k).floor() as i64; x.fo = (x.fo as f64 * k).floor() as i64;
            }
        }
        let mut comps: Vec<WObj> = vec![];
        let mut pos = 0i64;
        for (i, c) in cs.iter().enumerate() {
            let x = &xs[i];
            let n = x.e - x.s;
            if n <= 0 { continue; }
            if let Some((pre, post, lin)) = x.xin {
                comps.push(transition(pre + post, pre, lin));
                pos -= pre + post;
            } else {
                // The gap, with the fade-out before it and the fade-in after it overlapping it.
                let gap = x.s + x.fi - pos;
                if gap > 0 { comps.push(filler(gap)); }
                if x.fi > 0 { comps.push(transition(x.fi, 0, c.fade_in_lin)); }
                pos = x.s;
            }
            comps.push(clip_segment(c, x.s, n));
            pos += n;
            if x.fo > 0 { comps.push(transition(x.fo, x.fo, c.fade_out_lin)); pos -= x.fo; }
        }
        if seq_len > pos { comps.push(filler(seq_len - pos)); }
        let mut seg = obj("Sequence", vec![("DataDefinition", SOUND.into()), ("Length", len(seq_len)), ("Components", comps.into())]);
        match &t.volume {
            Some(v) if !v.is_empty() => seg = op(OP_GAIN, PARAM_AMPLITUDE, seq_len, seg, Val::Line(v.iter().map(|&(f, db)| (f as f64, amp(db))).collect())),
            _ if t.volume_db != 0.0 => seg = op(OP_GAIN, PARAM_AMPLITUDE, seq_len, seg, Val::Const(amp(t.volume_db))),
            _ => {}
        }
        match &t.pan_auto {
            Some(v) if !v.is_empty() => seg = op(OP_PAN, PARAM_PAN, seq_len, seg, Val::Line(v.iter().map(|&(f, p)| (f as f64, (p + 1.0) / 2.0)).collect())),
            _ if t.pan != 0.0 => seg = op(OP_PAN, PARAM_PAN, seq_len, seg, Val::Const((t.pan + 1.0) / 2.0)),
            _ => {}
        }
        slots.push(obj("TimelineMobSlot", vec![("SlotID", (ti as i64 + 2).into()), ("SlotName", t.name.clone().into()), ("PhysicalTrackNumber", (ti as i64 + 1).into()),
            ("EditRate", rate_v()), ("Origin", 0.into()), ("Segment", seg.into())]));
    }

    if !seq.markers.is_empty() {
        let per_sec = fps.0 as f64 / fps.1 as f64;
        let mut ms: Vec<&(i64, String)> = seq.markers.iter().collect();
        ms.sort_by_key(|m| m.0);
        slots.push(obj("EventMobSlot", vec![("SlotID", 1000.into()), ("SlotName", "Markers".into()), ("EditRate", rat(fps.0, fps.1)),
            ("Segment", obj("Sequence", vec![("DataDefinition", DESCRIPTIVE.into()), ("Components", ms.iter().map(|m|
                obj("DescriptiveMarker", vec![("DataDefinition", DESCRIPTIVE.into()), ("Position", len(jr(m.0 as f64 / seq.rate as f64 * per_sec) as i64)),
                    ("Comment", (if m.1.is_empty() { "Marker".to_string() } else { m.1.clone() }).into())])).collect::<Vec<_>>().into())]).into())]));
    }

    mobs.push(obj("CompositionMob", vec![("MobID", V::Bytes(new_mob_id(&mut rnd))), ("Name", seq.name.clone().into()), ("LastModified", now.clone()), ("CreationTime", now.clone()),
        ("UsageCode", USAGE_TOP_LEVEL.into()), ("Slots", slots.into())]));

    // ---------- The definitions the file refers to ----------
    let def = |cls: &str, id: &str, name: &str, more: Vec<(&str, V)>| {
        let mut v: Vec<(&str, V)> = vec![("Identification", id.into()), ("Name", name.into()), ("Description", "".into())];
        v.extend(more);
        obj(cls, v)
    };
    let op_def = |id: &str, name: &str, inputs: i64, params: Vec<&str>| {
        let mut m: Vec<(&str, V)> = vec![("DataDefinition", SOUND.into()), ("IsTimeWarp", false.into()), ("NumberInputs", inputs.into()), ("Bypass", 0.into())];
        if !params.is_empty() { m.push(("ParametersDefined", V::List(params.into_iter().map(|p| p.into()).collect()))); }
        def("OperationDefinition", id, name, m)
    };
    let dictionary = obj("Dictionary", vec![
        ("DataDefinitions", vec![def("DataDefinition", SOUND, "DataDef_Sound", vec![]), def("DataDefinition", TIMECODE, "DataDef_Timecode", vec![]),
            def("DataDefinition", DESCRIPTIVE, "DataDef_DescriptiveMetadata", vec![])].into()),
        ("ContainerDefinitions", vec![def("ContainerDefinition", CONTAINER_AAF, "ContainerDef_AAF", vec![])].into()),
        ("CodecDefinitions", vec![def("CodecDefinition", CODEC_WAVE, "WAVE Codec", vec![("FileDescriptorClass", CLASS_WAVE_DESCRIPTOR.into()), ("DataDefinitions", V::List(vec![SOUND.into()]))])].into()),
        ("ParameterDefinitions", vec![def("ParameterDefinition", PARAM_LEVEL, "Level", vec![("Type", TYPE_RATIONAL.into())]),
            def("ParameterDefinition", PARAM_AMPLITUDE, "Amplitude multiplier", vec![("Type", TYPE_RATIONAL.into())]),
            def("ParameterDefinition", PARAM_PAN, "Pan value", vec![("Type", TYPE_RATIONAL.into())])].into()),
        ("OperationDefinitions", vec![op_def(OP_GAIN, "Mono Audio Gain", 1, vec![PARAM_AMPLITUDE]), op_def(OP_PAN, "Mono Audio Pan", 1, vec![PARAM_PAN]),
            op_def(OP_DISSOLVE, "Mono Audio Dissolve", 2, vec![PARAM_LEVEL]), op_def(OP_COMBINER, "Audio Channel Combiner", -1, vec![])].into()),
        ("InterpolationDefinitions", vec![def("InterpolationDefinition", INTERP_LINEAR, "LinearInterp", vec![]), def("InterpolationDefinition", INTERP_LOG, "LogInterp", vec![])].into()),
    ]);

    let v = env!("CARGO_PKG_VERSION");
    let parts: Vec<i64> = v.split('.').map(|x| x.parse().unwrap_or(0)).collect();
    let part = |i: usize| V::I(parts.get(i).copied().unwrap_or(0) as i128);
    let platform = if cfg!(target_os = "macos") { "Mac OS X" } else if cfg!(windows) { "Windows" } else { "Linux" };
    let header = obj("Header", vec![
        ("ByteOrder", 0x4949.into()), ("LastModified", now.clone()), ("Version", V::Rec(vec![V::I(1), V::I(1)])), ("ObjectModelVersion", 1.into()), ("OperationalPattern", EDIT_PROTOCOL.into()),
        ("IdentificationList", vec![obj("Identification", vec![("CompanyName", "Togeda".into()), ("ProductName", "Togeda".into()), ("ProductVersionString", v.into()),
            ("ProductVersion", V::Rec(vec![part(0), part(1), part(2), V::I(0), "VersionReleased".into()])), ("ProductID", PRODUCT_ID.into()), ("Date", now.clone()),
            ("Platform", platform.into()), ("GenerationAUID", new_auid(&mut rnd).into())])].into()),
        ("Dictionary", dictionary.into()),
        ("Content", obj("ContentStorage", vec![("Mobs", mobs.into()), ("EssenceData", essence.into())]).into()),
    ]);
    AafWriter::default().file(header, out)
}

#[cfg(test)]
mod line_tests {
    #[test]
    fn a_lane_past_the_end_keeps_its_curve() {
        // Full left to full right over twice the audio: at the audio's end it is in the middle.
        assert_eq!(super::line_within(&[(0.0, 0.0), (200.0, 1.0)], 100.0), vec![(0.0, 0.0), (100.0, 0.5)]);
        assert_eq!(super::line_within(&[(0.0, 0.2), (50.0, 0.4)], 100.0), vec![(0.0, 0.2), (50.0, 0.4)]);
        assert_eq!(super::line_within(&[(150.0, 0.7), (300.0, 0.1)], 100.0), vec![(0.0, 0.7)]);
    }
}
