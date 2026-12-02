//! Reads an editor's AAF (Premiere Pro, Media Composer, Resolve, Pro Tools) into a plan the import writes (web
//! aaf/read.ts): the top-level sequence's audio tracks, each clip at its time from the start of the sequence with the
//! audio it plays (followed through master clips to the file), its gain, gain keyframes, fades and crossfades; the
//! sequence's start timecode; markers; and the audio files, embedded in the AAF or linked by path.
use super::objects::{indirect_number, p, Aaf, Obj};
use super::pcm::wav_header;
use anyhow::{anyhow, Result};
use std::collections::{BTreeMap, HashMap};

const SOUND: [&str; 2] = ["01030202-0200-0000-060e-2b3404010101", "78e1ebe1-6cef-11d2-807d-006008143e6f"];
const TIMECODE: [&str; 2] = ["01030201-0100-0000-060e-2b3404010101", "7f275e81-77e5-11d2-807f-006008143e6f"];
const OP_GAIN: [&str; 2] = ["9d2ea894-0968-11d3-8a38-0050040ef7d2", "9d2ea895-0968-11d3-8a38-0050040ef7d2"];
const OP_PAN: &str = "9d2ea893-0968-11d3-8a38-0050040ef7d2";
const OP_CHANNELS: &str = "6b46dd7a-132d-4856-ab21-8b751d8462ec"; // AudioChannelCombiner
const PARAM_AMPLITUDE: &str = "e4962321-2267-11d3-8a4c-0050040ef7d2";
const INTERP_LINEAR: &str = "5b6c85a4-0ede-11d3-80a9-006008143e6f";
const TOP_LEVEL: &str = "0d010102-0101-0700-060e-2b3404010101";
const SUB_CLIP: [&str; 3] = ["0d010102-0101-0500-060e-2b3404010101", "0d010102-0101-0600-060e-2b3404010101", "0d010102-0101-0800-060e-2b3404010101"];

/// One audio file the AAF plays: inside it (`blob`) or linked by `url`.
#[derive(Clone, Debug, Default)]
pub struct Source { pub key: String, pub name: String, pub blob: Option<Vec<u8>>, pub url: Option<String>, pub channels: u32, pub rate: f64, pub bits: u32 }
/// Where a clip's audio comes from: a file, its channel (0 is the first; None all of them), and the second in it the clip starts at.
#[derive(Clone, Debug, PartialEq)]
pub struct Part { pub source: String, pub ch: Option<u32>, pub offset: f64 }
#[derive(Clone, Debug)]
pub struct Clip {
    pub name: String,
    /// Seconds from the sequence's start.
    pub start: f64, pub length: f64,
    /// One part per channel (a stereo clip from two mono files has two).
    pub parts: Vec<Part>,
    pub gain_db: f64,
    /// Gain keyframes: (fraction of the clip 0..1, dB on top of `gain_db`).
    pub gain: Vec<(f64, f64)>,
    pub fade_in: f64, pub fade_out: f64, pub fade_in_lin: bool, pub fade_out_lin: bool,
    /// A crossfade with the clip before: it starts this many seconds before this clip's start (its fade-in runs on after).
    pub xf: Option<f64>,
    /// Muted in the editor (Media Composer's clip mute): it comes in muted.
    pub mute: bool,
}
#[derive(Clone, Debug)]
pub struct Track { pub name: String, pub clips: Vec<Clip>, pub volume_db: f64 }
#[derive(Clone, Debug, Default)]
pub struct Plan {
    pub app: String, pub name: String,
    /// The timecode at the sequence's start, as frames at `fps`; None when the file has none.
    pub tc: Option<i64>, pub fps: f64, pub df: bool,
    pub tracks: Vec<Track>,
    pub sources: BTreeMap<String, Source>,
    pub markers: Vec<(f64, String)>,
    pub changed: Vec<String>, pub skipped: Vec<String>,
}

#[derive(Clone)]
struct Ctx { gain_db: f64, gain: Vec<(f64, f64)>, name: Option<String>, mute: bool }
type Rate = (i32, i32);
fn secs(units: i64, r: Rate) -> f64 { if r.0 != 0 { units as f64 * r.1 as f64 / r.0 as f64 } else { 0.0 } }
fn db(amp: f64) -> f64 { if amp > 0.0 { 20.0 * amp.log10() } else { -144.0 } }

/// A gain line's points cut to the window lo..hi (the same units as the points): points outside go, the value at a cut edge stays as a point there.
pub fn crop_gain(pts: &[(f64, f64)], lo: f64, hi: f64) -> Vec<(f64, f64)> {
    if pts.is_empty() { return vec![]; }
    let mut sorted = pts.to_vec();
    sorted.sort_by(|a, b| a.0.total_cmp(&b.0));
    let value_at = |x: f64| -> f64 {
        if x <= sorted[0].0 { return sorted[0].1; }
        for i in 1..sorted.len() {
            let ((x1, v1), (x0, v0)) = (sorted[i], sorted[i - 1]);
            if x <= x1 { return if x1 == x0 { v1 } else { v0 + (v1 - v0) * (x - x0) / (x1 - x0) }; }
        }
        sorted[sorted.len() - 1].1
    };
    let inside: Vec<(f64, f64)> = sorted.iter().copied().filter(|p| p.0 >= lo && p.0 <= hi).collect();
    let mut out = vec![];
    if sorted[0].0 < lo && !inside.first().is_some_and(|p| p.0 == lo) { out.push((lo, value_at(lo))); }
    out.extend(inside.iter().copied());
    if sorted[sorted.len() - 1].0 > hi && !inside.last().is_some_and(|p| p.0 == hi) { out.push((hi, value_at(hi))); }
    out
}
/// Gain keyframes (fractions of a clip `old_len` long) for the part of it from `from` to `to` seconds: fractions of that part, boundary values kept.
fn rebase_gain(gain: &[(f64, f64)], from: f64, to: f64, old_len: f64) -> Vec<(f64, f64)> {
    let len = to - from;
    if gain.is_empty() || len <= 0.0 || old_len <= 0.0 { return vec![]; }
    let abs: Vec<(f64, f64)> = gain.iter().map(|(f, d)| (f * old_len, *d)).collect();
    crop_gain(&abs, from, to).into_iter().map(|(t, d)| ((t - from) / len, d)).collect()
}

struct Hit<'a> { mob: Obj<'a>, offset: f64, ch: Option<u32>, name: Option<String> }
struct Resolved { parts: Vec<Part>, ctx: Ctx, at: Option<f64>, length: Option<f64> }

struct Reader<'a> {
    mobs: HashMap<String, Obj<'a>>,
    essence: HashMap<String, Obj<'a>>,
    plan: Plan,
    notes: Vec<String>,
    depth: usize,
    /// Clips left out for nesting too deeply (a channel combiner with one of them is left out whole).
    deep: usize,
}

pub fn read_aaf(data: Vec<u8>) -> Result<Plan> {
    let f = Aaf::open(data)?;
    let header = f.root().reference(p::RootHeader).ok_or_else(|| anyhow!("not an AAF file"))?;
    let content = header.reference(p::HeaderContent).ok_or_else(|| anyhow!("the AAF file has no content"))?;
    let ids = header.list(p::IdentificationList);
    let mut app: Vec<String> = vec![];
    if let Some(last) = ids.last() {
        for s in [last.str(p::CompanyName), last.str(p::ProductName)].into_iter().flatten().filter(|s| !s.is_empty()) { if !app.contains(&s) { app.push(s); } }
    }
    let app = if app.is_empty() { "an editor".to_string() } else { app.join(" ") };
    let mut mobs = HashMap::new();
    let mut all = vec![];
    for m in content.list(p::Mobs) { if let Some(id) = m.mob_id(p::MobID) { all.push(m.clone()); mobs.insert(id, m); } }
    let mut essence = HashMap::new();
    for e in content.list(p::EssenceData) { if let Some(id) = e.mob_id(p::EssenceMobID) { essence.insert(id, e); } }
    let comp = pick_sequence(all.iter().filter(|m| m.is("CompositionMob")).collect()).ok_or_else(|| anyhow!("the AAF file has no sequence"))?;
    let mut r = Reader { mobs, essence, plan: Plan { app, name: comp.str(p::MobName).unwrap_or_default(), fps: 25.0, ..Default::default() }, notes: vec![], depth: 0, deep: 0 };
    r.sequence(&comp)?;
    let notes = std::mem::take(&mut r.notes);
    r.plan.changed.extend(notes);
    Ok(r.plan)
}

/// The sequence to import: the top-level one with the most audio, else the one nothing else uses.
fn pick_sequence<'a>(comps: Vec<&Obj<'a>>) -> Option<Obj<'a>> {
    let top: Vec<&Obj> = comps.iter().copied().filter(|c| c.auid(p::UsageCode).as_deref() == Some(TOP_LEVEL)).collect();
    let rest: Vec<&Obj> = comps.iter().copied().filter(|c| !c.auid(p::UsageCode).is_some_and(|u| SUB_CLIP.contains(&u.as_str()))).collect();
    let pool = if !top.is_empty() { top } else if !rest.is_empty() { rest } else { comps };
    let mut best: Option<(&Obj, i32)> = None;
    for c in pool {
        let n = c.list(p::Slots).iter().filter(|s| s.reference(p::Segment).is_some_and(|seg| SOUND.contains(&data_kind(&seg).as_str()))).count() as i32;
        if best.is_none_or(|b| n > b.1) { best = Some((c, n)); }
    }
    best.map(|b| b.0.clone())
}

/// A segment's data kind (its DataDefinition AUID), looking inside nested scopes.
fn data_kind(seg: &Obj) -> String { data_kind_in(seg, 0) }
fn data_kind_in(seg: &Obj, depth: usize) -> String {
    if let Some(k) = seg.auid(p::DataDefinition) { return k; }
    if depth < MAX_DEPTH && seg.is("NestedScope") { if let Some(s) = seg.list(p::NestedSlots).pop() { return data_kind_in(&s, depth + 1); } }
    String::new()
}
/// How deep segments may nest (scopes, selectors, sequences, operations) before a file counts as malformed.
const MAX_DEPTH: usize = 64;

/// Channels, rate and bits from a WAVE descriptor's summary (the file's RIFF header).
fn wave_format(b: &[u8]) -> Option<(u32, f64, u32)> {
    let mut o = 12;
    while o + 8 <= b.len() {
        let id = &b[o..o + 4];
        let size = u32::from_le_bytes(b[o + 4..o + 8].try_into().ok()?) as usize;
        if id == b"fmt " && o + 24 <= b.len() {
            let u16at = |i: usize| u16::from_le_bytes([b[i], b[i + 1]]) as u32;
            return Some((u16at(o + 10), u32::from_le_bytes(b[o + 12..o + 16].try_into().ok()?) as f64, u16at(o + 22)));
        }
        o += 8 + size + (size & 1);
    }
    None
}

fn file_name(url: &str) -> Option<String> {
    let last = url.rsplit(['/', '\\']).next().unwrap_or("");
    let b = last.as_bytes();
    let (mut out, mut i) = (vec![], 0);
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Some(v) = last.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok()) { out.push(v); i += 3; continue; }
        }
        out.push(b[i]);
        i += 1;
    }
    let s = String::from_utf8_lossy(&out).to_string();
    if s.is_empty() { None } else { Some(s) }
}

fn clock(sec: f64) -> String {
    let s = sec.max(0.0).floor() as u64;
    format!("{}:{:02}:{:02}", s / 3600, (s / 60) % 60, s % 60)
}

impl<'a> Reader<'a> {
    /// The component of a slot's segment playing at `sec`, and where in it.
    fn at(&self, seg: &Obj<'a>, sec: f64, rate: Rate) -> Option<(Obj<'a>, f64)> {
        if !seg.is("Sequence") { return Some((seg.clone(), sec)); }
        let mut pos = 0.0;
        let comps = seg.list(p::Components);
        for c in &comps {
            let len = secs(c.i64(p::Length).unwrap_or(0), rate);
            if c.is("Transition") { pos -= len; continue; }
            if len > 0.0 && sec >= pos && sec < pos + len { return Some((c.clone(), sec - pos)); }
            pos += len;
        }
        // Just past the end (a handle): the last piece.
        let end = comps.iter().rev().find(|c| !c.is("Transition"))?;
        if sec >= pos - 1e-9 { Some((end.clone(), sec - (pos - secs(end.i64(p::Length).unwrap_or(0), rate)))) } else { None }
    }

    /// Where a source clip's audio is: the file's source mob, the second in it, its channel, and the first named master clip met.
    fn chase(&self, clip: &Obj<'a>, local: f64, rate: Rate, depth: u32) -> Option<Hit<'a>> {
        let mob = self.mobs.get(&clip.mob_id(p::SourceID).unwrap_or_default())?.clone();
        if depth > 12 { return None; }
        let slot_id = clip.u32(p::SourceMobSlotID);
        let slot = mob.list(p::Slots).into_iter().find(|s| s.u32(p::SlotID) == slot_id)?;
        let r = slot.rational(p::EditRate).unwrap_or(rate);
        // StartTime counts in the edit units of the slot the clip sits on.
        let sec = secs(clip.i64(p::StartTime).unwrap_or(0), rate) + local;
        let ch_ids = clip.u32s(p::ChannelIDs);
        let ch = if ch_ids.len() == 1 && ch_ids[0] > 0 { Some(ch_ids[0] - 1) } else { None };
        let name = if mob.is("MasterMob") { mob.str(p::MobName) } else { None };
        let desc = if mob.is("SourceMob") { mob.reference(p::EssenceDescription) } else { None };
        let has_file = desc.as_ref().is_some_and(|d| d.is("FileDescriptor") || d.is("SoundDescriptor"));
        if has_file { return Some(Hit { mob, offset: sec, ch, name }); }
        let seg = slot.reference(p::Segment);
        let hit = seg.and_then(|s| self.at(&s, sec, r));
        let mut c = hit.as_ref().map(|h| h.0.clone());
        while let Some(x) = c.clone() {
            if !(x.is("OperationGroup") || x.is("EssenceGroup") || x.is("Selector")) { break; }
            c = if x.is("Selector") { x.reference(p::Selected) } else if x.is("EssenceGroup") { x.list(p::Choices).into_iter().next() } else { x.list(p::InputSegments).into_iter().next() };
        }
        let end_of_chain = |mob: Obj<'a>| if desc.is_some() { Some(Hit { mob, offset: sec, ch, name: None }) } else { None };
        let (Some(c), Some(hit)) = (c, hit) else { return end_of_chain(mob).map(|h| Hit { name, ..h }) };
        if !c.is("SourceClip") { return end_of_chain(mob).map(|h| Hit { name, ..h }); }
        match self.chase(&c, hit.1, r, depth + 1) {
            Some(d) => Some(Hit { ch: d.ch.or(ch), name: d.name.or(name), ..d }),
            None => end_of_chain(mob).map(|h| Hit { name, ..h }),
        }
    }

    /// The audio file a file source mob describes, added to the plan once. Its key.
    fn source(&mut self, mob: &Obj<'a>, master: Option<&str>) -> Option<String> {
        let key = mob.mob_id(p::MobID)?;
        if self.plan.sources.contains_key(&key) { return Some(key); }
        let mut desc = mob.reference(p::EssenceDescription)?;
        if desc.is("MultipleDescriptor") {
            if let Some(d) = desc.list(p::FileDescriptors).into_iter().find(|d| d.is("SoundDescriptor") || d.is("WAVEDescriptor") || d.is("AIFCDescriptor")) { desc = d; }
        }
        let rate = desc.rational(p::AudioSamplingRate).or_else(|| desc.rational(p::SampleRate));
        let mut channels = desc.u32(p::Channels).unwrap_or(1);
        let mut bits = desc.u32(p::QuantizationBits).unwrap_or(16);
        let mut hz = match rate { Some((n, d)) if d != 0 => n as f64 / d as f64, _ => 48000.0 };
        if let Some(w) = desc.raw_prop(p::WaveSummary).and_then(wave_format) { (channels, hz, bits) = w; }
        let mut blob = None;
        if let Some(stream) = self.essence.get(&key).and_then(|d| d.stream(p::EssenceStream)) {
            if desc.stream_size(stream) > 0 {
                let raw = desc.read_stream(stream).ok()?;
                let head = |a: usize, b: usize| raw.get(a..b).unwrap_or(&[]).to_vec();
                let (tag, kind) = (head(0, 4), head(8, 12));
                let riff = (tag == b"RIFF" || tag == b"RF64") && kind == b"WAVE";
                let aiff = tag == b"FORM" && (kind == b"AIFF" || kind == b"AIFC");
                blob = if riff || aiff { Some(raw) }
                    else if desc.is("AIFCDescriptor") { None } // raw AIFC samples without a header: not seen in practice
                    else { let mut w = wav_header(raw.len(), channels as u16, hz as u32, bits as u16, false); w.extend(raw); Some(w) }; // bare PCM
            }
        }
        let url = desc.list(p::Locator).iter().find_map(|l| l.str(p::URLString)).filter(|u| !u.is_empty());
        let name = mob.str(p::MobName).filter(|n| !n.is_empty()).or_else(|| master.map(str::to_string)).or_else(|| url.as_deref().and_then(file_name)).unwrap_or_else(|| "audio".into());
        self.plan.sources.insert(key.clone(), Source { key: key.clone(), name, blob, url, channels, rate: hz, bits });
        Some(key)
    }

    /// The parts and gain of a segment on a track (a source clip, maybe under gain or channel operations).
    fn resolve(&mut self, seg: &Obj<'a>, rate: Rate, len: f64, ctx: Ctx) -> Option<Resolved> {
        if self.depth >= MAX_DEPTH { self.deep += 1; self.note("A clip is nested too deeply to read, so it was left out."); return None; }
        self.depth += 1;
        let r = self.resolve_in(seg, rate, len, ctx);
        self.depth -= 1;
        r
    }
    fn resolve_in(&mut self, seg: &Obj<'a>, rate: Rate, len: f64, ctx: Ctx) -> Option<Resolved> {
        if seg.is("SourceClip") {
            let hit = self.chase(seg, 0.0, rate, 0)?;
            let key = self.source(&hit.mob, hit.name.as_deref())?;
            let name = ctx.name.clone().or(hit.name.clone());
            return Some(Resolved { parts: vec![Part { source: key, ch: hit.ch, offset: hit.offset }], ctx: Ctx { name, ..ctx }, at: None, length: None });
        }
        if seg.is("Selector") {
            // A muted clip: the editor selects silence, the clip is kept beside it.
            if let Some(s) = seg.reference(p::Selected) { if !s.is("Filler") { return self.resolve(&s, rate, len, ctx); } }
            let alt = seg.list(p::Alternates).into_iter().find(|a| !a.is("Filler"))?;
            return self.resolve(&alt, rate, len, Ctx { mute: true, ..ctx });
        }
        if seg.is("EssenceGroup") { let s = seg.list(p::Choices).into_iter().next()?; return self.resolve(&s, rate, len, ctx); }
        if seg.is("Sequence") {
            // One clip with filler around it: the clip keeps its place and length inside the segment.
            let all = seg.list(p::Components);
            let inner: Vec<&Obj> = all.iter().filter(|c| !c.is("Filler")).collect();
            if inner.len() != 1 { return None; }
            let mut from = 0.0;
            for c in &all { if c.same(inner[0]) { break; } from += secs(c.i64(p::Length).unwrap_or(0), rate); }
            let own = secs(inner[0].i64(p::Length).unwrap_or(0), rate);
            let child_len = if own > 0.0 { own } else { len - from };
            let outer_n = ctx.gain.len();
            let r = self.resolve(inner[0], rate, child_len, ctx)?;
            let shifted = from > 0.0 || child_len < len - 1e-9;
            if !shifted { return Some(r); }
            // Gain lines made outside this segment were fractions of all of it.
            let (outer, mine) = r.ctx.gain.split_at(outer_n.min(r.ctx.gain.len()));
            let mut gain = rebase_gain(outer, from, from + child_len, len);
            gain.extend_from_slice(mine);
            return Some(Resolved { ctx: Ctx { gain, ..r.ctx }, at: Some(from + r.at.unwrap_or(0.0)), length: Some(r.length.unwrap_or(child_len)), parts: r.parts });
        }
        if seg.is("OperationGroup") {
            let op = seg.auid(p::Operation).unwrap_or_default();
            let inputs = seg.list(p::InputSegments);
            if op == OP_CHANNELS {
                let mut parts = vec![];
                let mut c = ctx;
                let deep0 = self.deep;
                for input in &inputs {
                    if let Some(r) = self.resolve(input, rate, len, c.clone()) { parts.extend(r.parts); c = r.ctx; }
                }
                if self.deep > deep0 { return None; }
                return if parts.is_empty() { None } else { Some(Resolved { parts, ctx: c, at: None, length: None }) };
            }
            let mut next = ctx.clone();
            if OP_GAIN.contains(&op.as_str()) {
                for par in seg.list(p::Parameters) {
                    if par.auid(p::ParameterDefinition).as_deref() != Some(PARAM_AMPLITUDE) { continue; }
                    if par.is("ConstantValue") {
                        if let Some(v) = indirect_number(par.indirect(p::ConstantValue)) { next.gain_db += db(v); }
                    } else if par.is("VaryingValue") {
                        for pt in par.list(p::PointList) {
                            let (t, v) = (pt.rational(p::PointTime), indirect_number(pt.indirect(p::PointValue)));
                            if let (Some(t), Some(v)) = (t, v) { if t.1 != 0 { next.gain.push((t.0 as f64 / t.1 as f64, db(v))); } }
                        }
                        // Premiere writes a plain clip level as two equal keyframes.
                        let pts = &next.gain[ctx.gain.len()..];
                        if !pts.is_empty() && pts.iter().all(|x| (x.1 - pts[0].1).abs() < 1e-6) { next.gain_db += pts[0].1; next.gain.truncate(ctx.gain.len()); }
                        else if par.auid(p::Interpolation).is_some_and(|i| i != INTERP_LINEAR) { self.note("Clip gain keyframes are joined by straight lines here, as Togeda draws them."); }
                    }
                }
            } else if op == OP_PAN { self.note("Clip pan isn't carried: Togeda pans tracks, not clips."); }
            else if !op.is_empty() { self.note("Audio effects on clips aren't carried; the clips play without them."); }
            return inputs.first().and_then(|i| self.resolve(i, rate, len, next));
        }
        None
    }

    fn note(&mut self, s: &str) { if !self.notes.iter().any(|n| n == s) { self.notes.push(s.to_string()); } }

    fn sequence(&mut self, comp: &Obj<'a>) -> Result<()> {
        let mut track_no = 0;
        for slot in comp.list(p::Slots) {
            let rate = slot.rational(p::EditRate).or_else(|| slot.rational(p::EventEditRate));
            let seg = slot.reference(p::Segment);
            let (Some(rate), Some(seg)) = (rate, seg) else { continue };
            if rate.0 == 0 { continue; }
            let kind = data_kind(&seg);
            if TIMECODE.contains(&kind.as_str()) && seg.is("Timecode") && self.plan.tc.is_none() {
                let fps = seg.u16(p::TimecodeFPS).unwrap_or(25) as f64;
                let drop = seg.bool(p::TimecodeDrop).unwrap_or(false);
                self.plan.tc = Some(seg.i64(p::TimecodeStart).unwrap_or(0));
                let r = rate.0 as f64 / rate.1 as f64;
                self.plan.fps = if (r - fps).abs() < 0.1 { r } else { fps * if drop || fps.fract() != 0.0 { 1000.0 / 1001.0 } else { 1.0 } };
                self.plan.df = drop;
                continue;
            }
            if slot.is("EventMobSlot") || (seg.is("Sequence") && !kind.is_empty() && !SOUND.contains(&kind.as_str()) && !TIMECODE.contains(&kind.as_str())) {
                let evs = if seg.is("Sequence") { seg.list(p::Components) } else { vec![seg.clone()] };
                for ev in evs {
                    if !ev.is("Event") { continue; }
                    self.plan.markers.push((secs(ev.i64(p::EventPosition).unwrap_or(0), rate), ev.str(p::EventComment).unwrap_or_default()));
                }
                continue;
            }
            if !SOUND.contains(&kind.as_str()) { continue; }
            track_no += 1;
            let name = slot.str(p::SlotName).map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).unwrap_or_else(|| format!("A{}", slot.u32(p::PhysicalTrackNumber).unwrap_or(track_no)));
            // Track-level gain: an operation wrapping the whole sequence.
            let mut body = Some(seg.clone());
            let mut volume_db = 0.0;
            while let Some(b) = body.clone() {
                if !b.is("OperationGroup") { break; }
                let op = b.auid(p::Operation).unwrap_or_default();
                if op == OP_CHANNELS { break; } // a combiner of the slot's channels: resolve keeps every input
                if OP_GAIN.contains(&op.as_str()) {
                    for par in b.list(p::Parameters) {
                        if par.auid(p::ParameterDefinition).as_deref() != Some(PARAM_AMPLITUDE) { continue; }
                        if par.is("ConstantValue") {
                            if let Some(v) = indirect_number(par.indirect(p::ConstantValue)) { volume_db += db(v); }
                        } else {
                            // Keeps its first level: the line's value at the sequence's start.
                            let mut first: Option<(f64, f64)> = None;
                            if par.is("VaryingValue") {
                                for pt in par.list(p::PointList) {
                                    if let (Some(t), Some(v)) = (pt.rational(p::PointTime), indirect_number(pt.indirect(p::PointValue))) {
                                        if t.1 != 0 && first.is_none_or(|f| (t.0 as f64 / t.1 as f64) < f.0) { first = Some((t.0 as f64 / t.1 as f64, v)); }
                                    }
                                }
                            }
                            if let Some(f) = first { volume_db += db(f.1); }
                            self.note("Track volume automation isn't carried yet; each track keeps its first level.");
                        }
                    }
                } else if op == OP_PAN { self.note("Track pan isn't carried yet."); }
                body = b.list(p::InputSegments).into_iter().next();
            }
            let Some(body) = body else { continue };
            let comps = if body.is("Sequence") { body.list(p::Components) } else { vec![body.clone()] };
            enum Item { Clip(Clip), Gap, Fade { at: f64, len: f64, cut: f64, lin: bool } }
            let mut items: Vec<Item> = vec![];
            let mut pos = 0.0;
            for c in &comps {
                let len = secs(c.i64(p::Length).unwrap_or(0), rate);
                if c.is("Transition") {
                    if len < 0.0 { continue; } // a malformed length would put the cut point out of range
                    pos -= len;
                    let mut lin = false;
                    if let Some(op) = c.reference(p::TransitionOperation) {
                        for par in op.list(p::Parameters) { if par.is("VaryingValue") { lin = par.auid(p::Interpolation).as_deref() == Some(INTERP_LINEAR); } }
                    }
                    items.push(Item::Fade { at: pos, len, cut: secs(c.i64(p::CutPoint).unwrap_or(0), rate), lin });
                    continue;
                }
                if c.is("Filler") || len <= 0.0 { items.push(Item::Gap); pos += len; continue; }
                match self.resolve(c, rate, len, Ctx { gain_db: 0.0, gain: vec![], name: None, mute: false }) {
                    Some(r) => {
                        let sc = c.is("SourceClip");
                        let fi = if sc { secs(c.i64(p::FadeInLength).unwrap_or(0), rate) } else { 0.0 };
                        let fo = if sc { secs(c.i64(p::FadeOutLength).unwrap_or(0), rate) } else { 0.0 };
                        let nm = r.ctx.name.clone().or_else(|| self.plan.sources.get(&r.parts[0].source).map(|s| s.name.clone())).unwrap_or_else(|| "Clip".into());
                        items.push(Item::Clip(Clip { name: nm, start: pos + r.at.unwrap_or(0.0), length: r.length.unwrap_or(len), parts: r.parts,
                            gain_db: r.ctx.gain_db, gain: r.ctx.gain, fade_in: fi, fade_out: fo, fade_in_lin: c.u8(p::FadeInType) == Some(1), fade_out_lin: c.u8(p::FadeOutType) == Some(1), xf: None, mute: r.ctx.mute }));
                    }
                    None => {
                        items.push(Item::Gap);
                        self.plan.skipped.push(format!("A clip on {name} at {} plays audio the file doesn't describe, so it was left out.", clock(pos)));
                    }
                }
                pos += len;
            }
            // Transitions: a fade where a clip meets a gap, a crossfade where two clips meet.
            for i in 0..items.len() {
                let Item::Fade { at, len, cut, lin } = items[i] else { continue };
                let has_a = i > 0 && matches!(items[i - 1], Item::Clip(_));
                let has_b = matches!(items.get(i + 1), Some(Item::Clip(_)));
                if has_a && has_b {
                    // The cut is at the transition's cut point: the clip before stops there (its audio after is the handle the
                    // crossfade plays), the one after starts there.
                    let cut = cut.clamp(0.0, len);
                    let edit = at + cut;
                    let (left, right) = items.split_at_mut(i + 1);
                    let (Item::Clip(ca), Item::Clip(cb)) = (&mut left[i - 1], &mut right[0]) else { continue };
                    let (old_a, old_b, shift) = (ca.length, cb.length, edit - cb.start);
                    ca.length = (edit - ca.start).max(0.0);
                    ca.gain = rebase_gain(&ca.gain, 0.0, ca.length, old_a);
                    for part in &mut cb.parts { part.offset += shift; }
                    cb.length -= shift;
                    cb.gain = rebase_gain(&cb.gain, shift, old_b, old_b); // keyframes stay at their own times in the audio
                    cb.start = edit;
                    cb.xf = Some(cut);
                    cb.fade_in = len - cut;
                    cb.fade_in_lin = lin;
                    ca.fade_out = 0.0;
                } else if has_b {
                    if let Item::Clip(cb) = &mut items[i + 1] { cb.fade_in = len; cb.fade_in_lin = lin; }
                } else if has_a {
                    if let Item::Clip(ca) = &mut items[i - 1] { ca.fade_out = len; ca.fade_out_lin = lin; }
                }
            }
            let clips = items.into_iter().filter_map(|it| match it { Item::Clip(c) if c.length > 0.0 => Some(c), _ => None }).collect();
            self.plan.tracks.push(Track { name, volume_db, clips });
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const REEL: &[u8] = include_bytes!("../../tests/fixtures/reel.aaf");
    const TC: i64 = 10 * 3600 * 25;
    fn near(a: f64, b: f64, what: &str) { assert!((a - b).abs() <= 1e-6, "{what}: {a} is not {b}"); }

    #[test]
    fn a_premiere_style_sequence_has_its_tracks_clips_timecode_and_markers() {
        let plan = read_aaf(REEL.to_vec()).unwrap();
        assert_eq!((plan.app.as_str(), plan.name.as_str()), ("Adobe Premiere Pro", "Reel 1"));
        assert_eq!((plan.tc, plan.fps, plan.df), (Some(TC), 25.0, false));
        assert_eq!(plan.tracks.iter().map(|t| (t.name.as_str(), t.clips.len())).collect::<Vec<_>>(), [("Dialog", 2), ("Music", 1), ("FX", 1)]);
        assert_eq!(plan.markers, vec![(2.0, "Scene 2".to_string()), (5.0, "Cut".to_string())]);
        assert!(plan.skipped.is_empty() && plan.changed.is_empty(), "{:?} {:?}", plan.skipped, plan.changed);
    }

    #[test]
    fn crossfade_fades_clip_gain_and_gain_keyframes() {
        let plan = read_aaf(REEL.to_vec()).unwrap();
        let (a, b) = (&plan.tracks[0].clips[0], &plan.tracks[0].clips[1]);
        assert_eq!(a.name, "Dialog 01.wav");
        near(a.start, 1.0, "a second of filler first");
        near(a.length, 3.48, "the first clip ends at the cut (12 of the transition's 25 frames)");
        near(a.parts[0].offset, 2.0, "it plays from 2 s into the file");
        near(a.gain_db, -6.0, "clip gain");
        assert_eq!(a.fade_out, 0.0);
        near(b.start, 4.48, "the second clip starts at the cut");
        near(b.parts[0].offset, 8.48, "and plays from the cut in its audio");
        near(b.length, 2.52, "to its end");
        near(b.xf.unwrap(), 0.48, "the crossfade starts at the transition");
        near(b.fade_in, 0.52, "and runs on past the cut");
        near(b.fade_out, 0.4, "a fade-out where the clip meets filler");
        assert!(b.fade_out_lin && !b.fade_in_lin);
        let g: Vec<(f64, f64)> = b.gain.iter().map(|(t, d)| (*t, (d * 1000.0).round() / 1000.0)).collect();
        assert_eq!(g, vec![(0.0, -1.92), (1.0, -12.0)], "keyframes keep their times in the audio");
        assert_eq!(b.gain_db, 0.0);
    }

    #[test]
    fn a_stereo_pair_of_mono_files_track_gain_and_a_muted_bare_pcm_clip() {
        let plan = read_aaf(REEL.to_vec()).unwrap();
        near(plan.tracks[1].volume_db, -3.0, "track gain");
        let m = &plan.tracks[1].clips[0];
        assert_eq!(m.parts.iter().map(|p| plan.sources[&p.source].name.as_str()).collect::<Vec<_>>(), ["Score.L", "Score.R"]);
        let door = &plan.tracks[2].clips[0];
        assert!(door.mute);
        near(door.start, 2.0, "after two seconds of filler");
        let s = &plan.sources[&door.parts[0].source];
        assert_eq!((s.channels, s.rate, s.bits), (1, 8000.0, 24));
        let b = s.blob.as_ref().unwrap();
        assert_eq!(&b[..4], b"RIFF", "bare PCM gets a WAV header");
        assert_eq!(b.len(), 44 + 8000 * 2 * 3);
        let dlg = &plan.sources[&plan.tracks[0].clips[0].parts[0].source];
        assert_eq!(dlg.blob.as_ref().unwrap().len(), 44 + 8000 * 12 * 2, "the embedded WAV comes back whole");
    }

    #[test]
    fn a_gain_line_is_cut_to_a_window_keeping_the_edge_values() {
        assert_eq!(crop_gain(&[(0.0, 0.0), (10.0, -10.0)], 2.0, 6.0), vec![(2.0, -2.0), (6.0, -6.0)]);
        assert_eq!(crop_gain(&[(0.0, 0.0), (4.0, -4.0)], 0.0, 4.0), vec![(0.0, 0.0), (4.0, -4.0)]);
        assert!(crop_gain(&[], 0.0, 1.0).is_empty());
    }

    #[test]
    fn something_that_is_not_an_aaf_is_refused() {
        assert!(read_aaf(b"nope".to_vec()).is_err());
        let mut cut = REEL.to_vec();
        cut.truncate(2000);
        assert!(read_aaf(cut).is_err(), "a cut-short file is an error, not a crash");
    }
}
