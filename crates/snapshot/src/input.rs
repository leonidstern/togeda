//! What the snapshot writer needs from a project: the values `Model` hands `Engine.fill`
//! (web/src/arrange/engine.ts (deleted with the web editor)) as plain data. An adapter fills it from `togeda_project::Project`
//! (`adapter.rs`) or from the TypeScript model's extractor (parity/extract.ts, as JSON).
//!
//! Positions are the model's own: clips' spans are in source frames and ticks (960 per beat), the way
//! `Clip.span` is; the tempo map turns ticks into frames here, as `Model.ticksToFrames` does.

use crate::tempo::TempoPoint;
use serde::Deserialize;
use std::collections::HashMap;

/// A fade's shape: "eqp" (equal power), "lin", or a linear fade's bend -1..1.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(untagged)]
pub enum Shape { Bend(f64), Name(NamedShape) }
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
pub enum NamedShape { #[serde(rename = "eqp")] Eqp, #[serde(rename = "lin")] Lin }
impl Shape {
    pub const LIN: Shape = Shape::Name(NamedShape::Lin);
    pub const EQP: Shape = Shape::Name(NamedShape::Eqp);
    /// The engine's code: 2 for equal power, otherwise the bend (`shapeCode`, model.ts).
    pub fn code(self) -> f64 {
        match self { Shape::Name(NamedShape::Eqp) => 2.0, Shape::Name(NamedShape::Lin) => 0.0, Shape::Bend(b) => b }
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct TrackIn {
    pub id: String,
    /// A return track (A to D), not an audio track.
    #[serde(default)] pub ret: bool,
    #[serde(default)] pub vca: bool,
    #[serde(default)] pub off: bool,
    #[serde(default)] pub mute: bool,
    #[serde(default)] pub safe: bool,
    #[serde(default)] pub vca_of: Option<String>,
    #[serde(default)] pub pan: f64,
    #[serde(default)] pub volume_db: f64,
    /// Sends to returns: (return id, level in dB, pre-fader).
    #[serde(default)] pub sends: Vec<(String, f64, bool)>,
    /// The first plug-in is an instrument: notes go to it, not the test tone.
    #[serde(default)] pub instrument: bool,
    /// A kit's muted pads (pitches that make no sound).
    #[serde(default)] pub quiet_pitches: Vec<u8>,
    /// The track whose audio (before its plug-ins) this one's plug-ins hear as their sidechain (user devices).
    #[serde(default)] pub side: Option<String>,
}

#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct NoteIn {
    pub id: String, pub p: f64, pub t: f64, pub d: f64, pub v: f64,
    #[serde(default)] pub c: Option<f64>,
    #[serde(default)] pub r: Option<f64>,
    #[serde(default)] pub off: bool,
}
#[derive(Debug, Clone, Deserialize)]
pub struct CcIn { pub t: f64, pub st: i64, pub d1: i64, pub d2: i64 }

#[derive(Debug, Clone, Deserialize)]
pub struct Span { pub t: String, pub s: f64, pub o: f64, pub n: f64 }

#[derive(Debug, Clone, Deserialize)]
pub struct ClipIn {
    pub id: String,
    pub span: Span,
    #[serde(default)] pub lane: Option<String>,
    #[serde(default)] pub mute: bool,
    #[serde(default)] pub midi: bool,
    /// Warp settings (model.ts `Clip.warp`), Seg. BPM (`wb`) and warp markers (`wm`: source frame, clip beat).
    #[serde(default)] pub warp: Option<crate::warp::WarpIn>,
    #[serde(default)] pub wb: Option<f64>,
    #[serde(default)] pub wm: Vec<(f64, f64)>,
    /// The frame a Time clip starts on when its anchor still holds (`Model.clipFrame`), else its tick's frame.
    #[serde(default)] pub frame: Option<f64>,
    #[serde(default)] pub blob: Option<String>,
    #[serde(default)] pub ch: Option<i32>,
    #[serde(default)] pub gain_db: f64,
    #[serde(default)] pub fades: Option<(f64, f64, Shape, Shape)>,
    #[serde(default)] pub ct: f64,
    /// Clip gain line: (source frame, dB).
    #[serde(default)] pub gp: Vec<(f64, f64)>,
    #[serde(default)] pub xf: Option<f64>,
    #[serde(default)] pub xs: Option<Shape>,
    /// MIDI clips: `Model.lengthTicks` (through the clip's steady 120 BPM warp map).
    #[serde(default)] pub length_ticks: Option<f64>,
    /// MIDI clips: the notes `playedIn` gives for the clip's whole range.
    #[serde(default)] pub notes: Vec<NoteIn>,
    /// MIDI clips: `ccEvents` over the whole range (t relative to the clip's source start).
    #[serde(default)] pub cc: Vec<CcIn>,
    /// MIDI clips: the raw controller lanes (`cc:<lane>` points in source ticks) and the loop `ml`; the writer
    /// reads `ccEvents` over each piece's own window from them (engine.ts midiNotes). `cc` stands in when absent.
    #[serde(default)] pub cc_lanes: Option<std::collections::BTreeMap<String, Vec<(f64, f64)>>>,
    #[serde(default)] pub ml: Option<(f64, f64)>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct AutoIn {
    pub node: String,
    /// "vol" (dB points) or "pan".
    pub target: String,
    /// (tick, value).
    pub pts: Vec<(f64, f64)>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SnapshotInput {
    pub rate: f64,
    pub bpm: f64,
    #[serde(default)] pub tempo: Vec<TempoPoint>,
    pub tracks: Vec<TrackIn>,
    #[serde(default)] pub returns: Vec<TrackIn>,
    #[serde(default)] pub main_id: Option<String>,
    /// Each track's Output in track order: Some(id) of the track or return it plays into, None for Main.
    #[serde(default)] pub routes: Vec<(String, Option<String>)>,
    /// Lanes that play (Read, with points).
    #[serde(default)] pub autos: Vec<AutoIn>,
    /// Every clip, in `Model.clips()` order.
    #[serde(default)] pub clips: Vec<ClipIn>,
    /// Frames of each audio file by hash (a file unknown here plays nothing).
    #[serde(default)] pub files: HashMap<String, f64>,
    /// Tracks soloed for this person.
    #[serde(default)] pub solo: Vec<String>,
    /// Main's volume in dB, written last as `master` (the caller's step in togeda.ts); None: no record.
    #[serde(default)] pub master_db: Option<f64>,
    /// An export's tail: clips stop at this frame.
    #[serde(default)] pub until: Option<f64>,
    #[serde(default)] pub note_seed: i64,
    /// Launched Session clips' pieces, this person's (launch.rs).
    #[serde(default)] pub launch: Vec<crate::launch::LaunchPiece>,
    /// Frames the Session takes over per track: (from, to), to may be infinite.
    #[serde(default)] pub cuts: HashMap<String, (f64, f64)>,
    /// What tracks with take lanes play (`Model.compPieces`), in track order: a lane clip from tick s to e.
    #[serde(default)] pub comps: Vec<CompIn>,
    /// Tracks that play through their plug-in chain in the app: track id → engine link (bridge `liveLinks`).
    #[serde(default)] pub links: HashMap<String, i32>,
    /// Main's link when its chain plays (a `masterLink` record); None writes no record.
    #[serde(default)] pub main_link: Option<i32>,
    /// Cue (Live's Solo/Cue switch in Cue mode, this person's): tracks and returns whose audio before the fader goes
    /// to the cue bus, those heard on the cue alone (a sound being surfed with Preview to Cue), and the cue volume in
    /// dB. Written only while one is on, so a snapshot without cue keeps its bytes. Playback only: exports pass none.
    #[serde(default)] pub cue: Vec<String>,
    #[serde(default)] pub cue_only: Vec<String>,
    #[serde(default)] pub cue_db: f64,
}

/// One piece of a track's comp: the part of take `clip` that plays from tick `s` to `e`.
#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct CompIn { pub track: String, pub clip: String, pub s: f64, pub e: f64 }

/// What `build` made: the bytes and which engine source id is which file.
#[derive(Debug, Clone)]
pub struct Built {
    pub bytes: Vec<u8>,
    /// Engine source ids: a file's SHA-256, or a warped clip's render key.
    pub sources: Vec<(u32, String)>,
    /// How each warped clip's render is made (the app makes it, and streams the clip meanwhile).
    pub renders: Vec<crate::warp::RenderSpec>,
}
