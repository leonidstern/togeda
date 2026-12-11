//! What a Togeda project holds, as plain data (web/src/arrange/model.ts, session.ts, collab.ts).
//! Names and shapes follow the TypeScript model so the parity script can compare them. Anything
//! the reader does not model stays in an `extra` map (raw JSON by key) so a writer never drops it.
use crate::tempo::{TempoMap, TempoPoint, SigChange, WarpMarker};
use serde::Serialize;
use serde_json::{Map, Value};
use std::collections::BTreeMap;

pub type Extra = Map<String, Value>;

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Span { pub t: String, pub s: f64, pub o: f64, pub n: f64 }

#[derive(Debug, Clone, Serialize)]
pub struct Lane { pub id: String, pub name: String, pub by: String, pub src: String, pub n: f64 }
#[derive(Debug, Clone, Serialize)]
pub struct Comp { pub id: String, pub s: f64, pub e: f64, pub lane: String, pub at: f64 }

#[derive(Debug, Clone, Serialize, Default)]
/// Configure's picture and knobs (the knobs are the card's pins too).
pub struct Look { pub kind: Option<String>, pub knobs: Option<Vec<String>> }
#[derive(Debug, Clone, Serialize, Default)]
pub struct Pads { pub mute: Vec<i64>, pub solo: Vec<i64> }

/// One insert on a track (model.ts FxSlot). `preset`, `was`, `info`, `offers`, `pad_on` are the checked JSON.
#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct FxSlot {
    pub key: String, pub plugin: String, pub name: String, pub vendor: String, pub format: String,
    pub bypass: bool, pub state: Option<String>, pub state_hash: Option<String>, pub by: String, pub pos: f64,
    pub params: BTreeMap<String, f64>, pub info: Option<Value>, pub rack: Option<String>, pub look: Look,
    pub preset: Option<Value>, pub folded: bool, pub inst: bool, pub kit: bool, pub pads: Option<Pads>,
    pub was: Option<Value>, pub offers: Option<Value>, pub pad_on: Option<Value>,
    pub extra: Extra,
}

#[derive(Debug, Clone, Serialize)]
pub struct MacroMap { pub slot: String, pub param: String, pub min: f64, pub max: f64 }
#[derive(Debug, Clone, Serialize)]
pub struct Macro { pub v: f64, pub name: Option<String>, pub maps: Vec<MacroMap> }
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FxRack {
    pub id: String, pub name: String, pub bypass: bool, pub folded: bool, pub show_macros: bool, pub show_devices: bool,
    pub macro_count: i64, pub macros: Vec<Macro>, pub preset: Option<Value>, pub extra: Extra,
}

/// A track, return or Main (model.ts Track). Groups and VCAs are tracks with `group` / `vca` set.
#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Track {
    pub id: String, pub kind: String, pub name: String, pub color: i64, pub volume_db: f64, pub pan: f64, pub mute: bool,
    pub lanes: Vec<Lane>, pub comp: BTreeMap<String, String>, pub comps: Vec<Comp>,
    pub fx: Vec<FxSlot>, pub racks: Vec<FxRack>, pub sends: BTreeMap<String, (f64, bool)>,
    pub out: Option<String>, pub input: Option<String>, pub timebase: String,
    pub group: bool, pub closed: bool, pub parent: Option<String>, pub depth: u32,
    pub vca: bool, pub vca_of: Option<String>, pub mix: Option<String>,
    pub safe: bool, pub off: bool, pub midi: bool, pub role: Option<String>,
    /// A kit made from tracks: where each pad came from (`kitFrom`).
    pub kit_from: Vec<Value>,
    pub extra: Extra,
}

#[derive(Debug, Clone, Serialize)]
pub struct Route { pub to: Option<String>, pub wanted: Option<String>, pub problem: Option<String> }

#[derive(Debug, Clone, Serialize)]
pub struct Warp { pub on: bool, pub mode: String, pub transpose: f64, pub formants: bool }

/// A MIDI note (model.ts Note): ticks from the clip's source start.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Note {
    pub id: String, pub p: i64, pub t: f64, pub d: f64, pub v: i64,
    pub lk: bool, pub c: Option<f64>, pub r: Option<f64>, pub off: bool, pub op: Option<Value>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Clip {
    pub id: String, pub span: Span, pub name: String, pub blob: Option<String>, pub ch: Option<i64>,
    pub gain_db: f64, pub fades: Option<Value>, pub ct: f64, pub lane: Option<String>,
    pub warp: Option<Warp>, pub wb: Option<f64>, pub wm: Vec<WarpMarker>, pub gp: Vec<(f64, f64)>,
    pub xf: Option<f64>, pub pv: Option<Value>, pub spot: bool, pub tf: Option<(f64, f64, String)>,
    pub mute: bool, pub lock: bool, pub color: Option<i64>, pub lg: Option<String>, pub xs: Option<String>,
    pub midi: bool, pub notes: Option<Vec<Note>>, pub ml: Option<(f64, f64)>, pub nl: bool, pub alias: Option<String>,
    pub cc: Option<BTreeMap<String, Vec<(f64, f64)>>>,
    pub offers: Option<Value>, pub offer_on: Option<String>,
    /// Where it ends, in ticks (model.ts clipEnd): its start plus its length under the tempo map and its warp.
    pub end_tick: f64,
    pub extra: Extra,
}

#[derive(Debug, Clone, Serialize)]
pub struct AutoPt { pub id: String, pub tick: f64, pub v: f64, pub sub: i64 }
#[derive(Debug, Clone, Serialize)]
pub struct AutoLane {
    pub node: String, pub target: String, pub read: bool, pub pts: Vec<AutoPt>,
    /// The node holds an `auto:<target>` key for it, and that key's raw `steps` (what a DAWproject export reads).
    #[serde(skip)] pub keyed: bool,
    #[serde(skip)] pub steps: Option<Value>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Marker {
    pub id: String, pub tick: f64, pub name: String, pub time: bool, pub color: Option<f64>,
    /// The section's note for agents (marker key `about`): written after "@" in its name ("Verse @dark, sparse").
    #[serde(skip_serializing_if = "Option::is_none")] pub about: Option<String>,
    /// Locked from Claude (marker key `noAgent`): `togeda` refuses an agent's run that changes this section's bars.
    #[serde(skip_serializing_if = "std::ops::Not::not", rename = "noAgent")] pub no_agent: bool,
    pub extra: Extra,
}
#[derive(Debug, Clone, Serialize)]
pub struct Section { pub key: String, pub start: f64, pub end: Option<f64>, pub name: String }

#[derive(Debug, Clone, Serialize)]
pub struct MixGroup { pub id: String, pub name: String, pub color: i64, pub on: bool }
#[derive(Debug, Clone, Serialize)]
pub struct ProjectFile {
    pub hash: String, pub name: String, pub frames: f64, pub folder: Option<String>, pub by: String, pub at: f64,
    pub deleted: bool, pub stamp: Option<f64>,
}
#[derive(Debug, Clone, Serialize)]
pub struct ProjectFolder { pub id: String, pub name: String, pub pos: f64 }

#[derive(Debug, Clone, Serialize)]
pub struct Scale { pub root: f64, pub mode: String }

/// The picture (model.ts video(), videoRate(), and the keys beside it).
#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Picture {
    pub video: Option<Value>, pub rate: Option<Value>, pub at: f64, pub cuts: Vec<f64>, pub copy: Option<Value>, pub locked: bool,
    pub versions: Vec<Value>, pub guide: Option<String>, pub pops: Option<String>,
    pub start_tc: Option<Value>, pub code_text: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SceneRow { pub id: String, pub name: String }
/// A Session View clip (session.ts SessionClip).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionClip {
    pub id: String, pub track: String, pub scene: String, pub o: f64, pub n: f64, pub name: String, pub blob: Option<String>,
    pub ch: Option<i64>, pub gain_db: f64, pub ct: f64, pub by: String, pub len: f64, pub r#loop: bool, pub lq: String,
    pub warp: Option<Warp>, pub wb: Option<f64>, pub wm: Vec<WarpMarker>,
    pub midi: bool, pub notes: Option<Vec<Note>>, pub ml: Option<(f64, f64)>,
    pub extra: Extra,
}
#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct SessionView { pub scenes: Vec<SceneRow>, pub clips: Vec<SessionClip>, pub launch_q: String, pub slots: BTreeMap<String, String> }

/// A comment thread (collab.ts Thread), from the comments doc.
#[derive(Debug, Clone, Serialize)]
pub struct Reply {
    pub id: String, pub author: String, pub at: f64, pub body: String, pub mentions: Vec<String>, pub voice: Option<Value>,
    pub orig: Option<Value>, pub choices: Option<Value>, pub recommend: Option<i64>,
    /// Pictures on it, names in the project's Chat Images (chat_images.rs).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub images: Vec<String>,
}
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Thread {
    pub id: String, pub author: String, pub at: f64, pub body: String,
    /// `{k: "clip"|"time"|"song", ..., piece?}` as checked.
    pub anchor: Value, pub mentions: Vec<String>, pub voice: Option<Value>, pub orig: Option<Value>,
    pub reactions: Option<Value>, pub resolved: Option<Value>, pub edited_at: Option<f64>,
    pub progress: Option<Value>, pub suggest: bool, pub heard: Option<Value>,
    /// Pictures on it, names in the project's Chat Images (chat_images.rs).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub images: Vec<String>,
    pub replies: Vec<Reply>, pub extra: Extra,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct LocalVersion {
    pub id: String, pub kind: String, pub name: Option<String>, pub at: f64, pub by: String, pub vv: String,
    pub deleted: bool, pub ed: Option<f64>,
}

/// Everything in a project the page reads.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Song {
    pub project_id: Option<String>,
    pub name: String,
    pub bpm: f64, pub rate: f64, pub sig: (u32, u32), pub master_id: Option<String>,
    pub tempo_points: Vec<TempoPoint>, pub sig_changes: Vec<SigChange>,
    pub tracks: Vec<Track>, pub returns: Vec<Track>, pub main: Option<Track>,
    pub routes: Vec<(String, Route)>,
    /// Arrangement clips in creation order. Shared with the reader, so an edit of one clip copies one clip.
    pub clips: Vec<std::sync::Arc<Clip>>,
    pub auto_lanes: Vec<AutoLane>, pub markers: Vec<Marker>, pub sections: Vec<Section>,
    pub mix_groups: Vec<MixGroup>, pub files: Vec<ProjectFile>, pub folders: Vec<ProjectFolder>,
    pub scale: Option<Scale>, pub grooves: Vec<Value>, pub score_plan: Option<Value>,
    pub picture: Picture,
    pub session: SessionView,
    pub notes: String, pub agent_decisions: Vec<Value>,
    /// Delete Time / Insert Silence counters by id (`dt:<id>` roots).
    pub shifts: BTreeMap<String, f64>,
    pub comments: Vec<Thread>,
    pub versions: Vec<LocalVersion>,
    /// Plug-in settings in the zip by SHA-256: their size in bytes.
    pub plugins: BTreeMap<String, usize>,
    /// `meta` keys the reader does not model, raw.
    pub meta_extra: Extra,
    /// Root containers the reader does not know, raw.
    pub roots_extra: Extra,
    #[serde(skip)]
    pub tempo: Option<TempoMap>,
}

/// The slot plays as if bypassed: the track is inactive, the slot is off, or its rack is.
pub fn fx_off(t: &Track, s: &FxSlot) -> bool {
    t.off || s.bypass || s.rack.as_ref().is_some_and(|r| t.racks.iter().any(|x| &x.id == r && x.bypass))
}

/// The notes a kit doesn't play: its muted pads, and with any solo on, every pad not soloed (model.ts `quietPads`).
pub fn quiet_pitches(slot: &FxSlot) -> Vec<u8> {
    let Some(p) = slot.pads.as_ref().filter(|_| slot.kit && !slot.bypass) else { return vec![] };
    if p.mute.is_empty() && p.solo.is_empty() { return vec![]; }
    (0u8..128).filter(|n| { let n = *n as i64; p.mute.contains(&n) || (!p.solo.is_empty() && !p.solo.contains(&n)) }).collect()
}

impl SessionClip {
    /// A MIDI slot clip as an arrangement clip at tick 0, `len` ticks long, so the piano roll can show and edit it
    /// (Live's Clip View for a Session clip). Its notes, loop and Lock for Agents are the slot clip's own; `rate` is
    /// the song's (a MIDI clip's source is a steady 120 BPM). None for an audio clip.
    pub fn as_midi_clip(&self, rate: f64) -> Option<Clip> {
        if !self.midi { return None; }
        let fpt = 60.0 / 120.0 / crate::PPQ * if rate > 0.0 { rate } else { 48000.0 };
        Some(Clip {
            id: self.id.clone(), span: Span { t: self.track.clone(), s: 0.0, o: self.o, n: (self.len * fpt).round().max(1.0) },
            name: self.name.clone(), blob: None, ch: None, gain_db: 0.0, fades: None, ct: self.ct, lane: None,
            warp: Some(Warp { on: true, mode: "repitch".into(), transpose: 0.0, formants: false }), wb: Some(120.0), wm: vec![], gp: vec![],
            xf: None, pv: None, spot: false, tf: None, mute: false, lock: false, color: None, lg: None, xs: None,
            midi: true, notes: Some(self.notes.clone().unwrap_or_default()), ml: self.ml,
            nl: self.extra.get("nl").is_some_and(|v| v.as_bool() == Some(true)), alias: None, cc: None,
            offers: None, offer_on: None, end_tick: self.len, extra: Default::default(),
        })
    }
}
