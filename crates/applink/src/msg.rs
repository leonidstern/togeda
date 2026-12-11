//! Typed messages of the Togeda app's WebSocket: `{"t": "<kind>", ...}` JSON text. The shapes follow
//! web/src/arrange/bridge/messages.ts (deleted with the web editor) (app to client) and the senders in crates/applink/src/client.rs and
//! native.ts (client to app); the handlers are in native/services/Bridge.cpp.
//!
//! JSON has no NaN: the app writes a plug-in's NaN as `null`, so numbers the app reads from plug-ins use
//! [`num0`] (null is 0, as the page's `num` does).

use std::collections::BTreeMap;

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

fn num0<'de, D: Deserializer<'de>>(d: D) -> Result<f64, D::Error> {
    Ok(Option::<f64>::deserialize(d)?.unwrap_or(0.0))
}
fn num0_opt<'de, D: Deserializer<'de>>(d: D) -> Result<Option<f64>, D::Error> {
    Ok(Some(Option::<f64>::deserialize(d)?.unwrap_or(0.0)))
}

/// The output in Native (io/NativeOut.h Info).
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct NativeOutInfo {
    pub buffer: i64,
    pub min: i64,
    pub max: i64,
    #[serde(deserialize_with = "num0")]
    pub rate: f64,
    #[serde(deserialize_with = "num0")]
    pub device_ms: f64,
    pub device: String,
    #[serde(default)]
    pub can_exclusive: Option<bool>,
    #[serde(default)]
    pub exclusive: Option<bool>,
    #[serde(default)]
    pub note: Option<String>,
    /// The outputs this Mac has now (Output Device, Leo 2026-12-02).
    #[serde(default)]
    pub devices: Vec<OutDevice>,
    /// The device playing (its Core Audio UID).
    #[serde(default)]
    pub uid: String,
    /// The device picked in Togeda; "" follows System Settings.
    #[serde(default)]
    pub picked: String,
    /// The playing device's output channels (Cue Out's pairs: channels / 2). 0 from an older app.
    #[serde(default)]
    pub channels: i64,
    /// The pair Cue Out plays on now (1 = outputs 3/4), 0 when none.
    #[serde(default)]
    pub cue_pair: i64,
    /// Bluetooth or AirPlay: Togeda leaves its rate and buffer size to macOS (2026-12-10). False from an older app.
    #[serde(default)]
    pub wireless: bool,
    /// Linux: the sound systems this computer runs (PipeWire, JACK, ALSA), each with the id that picks its default
    /// output ("pw:", "jack:", "alsa:"; io/LinuxAudio.h). Empty on a Mac.
    #[serde(default)]
    pub systems: Vec<OutDevice>,
    /// Linux: the system playing now, as its id ("pw:").
    #[serde(default)]
    pub system: String,
}

/// One output device: its Core Audio UID and name.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
pub struct OutDevice {
    pub uid: String,
    pub name: String,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct PluginDesc {
    pub id: String,
    pub format: String,
    pub name: String,
    pub vendor: String,
    pub version: String,
    pub category: String,
    #[serde(default)]
    pub tags: Option<String>,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct SlotStatus {
    pub key: String,
    pub plugin: String,
    #[serde(default)]
    pub name: Option<String>,
    pub status: String,
    #[serde(default)]
    pub error: Option<String>,
    #[serde(default)]
    pub warning: Option<String>,
    #[serde(default, deserialize_with = "num0_opt")]
    pub latency: Option<f64>,
    #[serde(default)]
    pub editor: Option<bool>,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct StatTrack {
    pub track: String,
    #[serde(default, deserialize_with = "num0")]
    pub load: f64,
    #[serde(default)]
    pub slots: Vec<StatSlot>,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct StatSlot {
    pub key: String,
    #[serde(default, deserialize_with = "num0")]
    pub load: f64,
    #[serde(default)]
    pub asleep: Option<bool>,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct Param {
    pub i: i64,
    pub id: String,
    pub name: String,
    pub unit: String,
    #[serde(deserialize_with = "num0")]
    pub v: f64,
    pub text: String,
    pub steps: i64,
    #[serde(default, deserialize_with = "num0_opt")]
    pub def: Option<f64>,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct ParamInfo {
    pub id: String,
    pub name: String,
    pub unit: String,
    #[serde(deserialize_with = "num0")]
    pub v: f64,
    pub text: String,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct PresetEntry {
    pub name: String,
    pub folder: String,
    pub file: bool,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct Place {
    pub id: String,
    pub name: String,
}

/// Main's loudness etc.: null before there is any.
pub type Loud = Vec<Option<f64>>;

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct Drops {
    #[serde(deserialize_with = "num0")]
    pub over: f64,
    #[serde(deserialize_with = "num0")]
    pub plugins: f64,
    #[serde(deserialize_with = "num0")]
    pub disk: f64,
    /// The plug-in behind them, when the app could tell (DropBlame.h): one per late track, and one for an overload.
    #[serde(default)]
    pub who: Vec<DropWho>,
}

/// A plug-in a dropout comes from: why ("plugins" late, "over" the Mac's overload), its track and the plug-in's name.
#[derive(Clone, Debug, Deserialize, PartialEq, Default)]
pub struct DropWho {
    #[serde(default)]
    pub cause: String,
    #[serde(default)]
    pub track: String,
    /// The track's name as the editor sent it with its chain (its id when it didn't).
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub plugin: String,
    #[serde(default, deserialize_with = "num0")]
    pub ms: f64,
}

/// An audio interface the app sees (messages.ts hwDevice).
#[derive(Clone, Debug, Deserialize, PartialEq, Default)]
pub struct HwDevice {
    pub id: String,
    pub name: String,
    pub ins: u32,
    pub outs: u32,
    /// The open interface's buffer (only on `device`).
    #[serde(default)]
    pub buffer: Option<u32>,
}

/// A MIDI controller's port (bridge io/Midi.h): whether Togeda uses it (`on`), whether it is open, and why not.
#[derive(Clone, Debug, Deserialize, PartialEq, Default)]
pub struct MidiPort {
    pub name: String,
    pub on: bool,
    #[serde(default)]
    pub open: bool,
    #[serde(default)]
    pub error: Option<String>,
}
impl ServerMsg {
    /// The interface's input pairs to offer as Inputs (inputs.ts interfacePairs): the open interface's, else the
    /// picked one's (or the first), at most 16.
    pub fn input_pairs(&self) -> Option<u32> {
        let ServerMsg::HwStatus { devices, picked, device, .. } = self else { return None };
        let d = device.as_ref().or_else(|| devices.iter().find(|d| &d.id == picked)).or(devices.first());
        Some((d.map_or(0, |d| d.ins) / 2).min(16))
    }
}

/// Messages from the app. A kind this client has no type for is [`ServerMsg::Unknown`] with the raw JSON.
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(tag = "t", rename_all = "camelCase")]
pub enum ServerMsg {
    Hello {
        nonce: String,
        #[serde(default)]
        version: Option<String>,
        #[serde(default)]
        formats: Vec<String>,
        #[serde(default)]
        can: Vec<String>,
    },
    Paired { id: String, token: String },
    Ready {
        #[serde(default)]
        mac: Option<String>,
    },
    Plugins {
        list: Vec<PluginDesc>,
        #[serde(default)]
        hidden: Vec<String>,
        #[serde(default)]
        scanning: Option<bool>,
    },
    Chain {
        track: String,
        stream: i64,
        #[serde(deserialize_with = "num0")]
        latency: f64,
        #[serde(default)]
        realign: Option<bool>,
        #[serde(default)]
        lead: Option<i64>,
        slots: Vec<SlotStatus>,
    },
    Latency {
        track: String,
        #[serde(deserialize_with = "num0")]
        samples: f64,
        #[serde(default)]
        realign: Option<bool>,
        #[serde(default)]
        lead: Option<i64>,
    },
    RenderLate { track: String, count: i64 },
    /// Load now (every second or so): each track's and each plug-in's share of one core while playing.
    Stats {
        #[serde(default, deserialize_with = "num0_opt")]
        cpu: Option<f64>,
        #[serde(default)]
        tracks: Vec<StatTrack>,
    },
    Params { track: String, key: String, list: Vec<Param> },
    Param {
        track: String,
        key: String,
        i: i64,
        #[serde(default)]
        id: Option<String>,
        #[serde(deserialize_with = "num0")]
        v: f64,
        text: String,
        #[serde(default)]
        echo: Option<bool>,
    },
    Dirty { track: String, key: String },
    /// A plug-in's settings (base64) as it reports them.
    State {
        track: String,
        key: String,
        plugin: String,
        data: String,
        #[serde(default)]
        params: Vec<ParamInfo>,
        #[serde(default)]
        req: Option<i64>,
    },
    Presets {
        track: String,
        key: String,
        list: Vec<PresetEntry>,
        #[serde(default)]
        req: Option<i64>,
    },
    PresetLoaded {
        track: String,
        key: String,
        plugin: String,
        data: String,
        #[serde(default)]
        params: Vec<ParamInfo>,
        #[serde(default)]
        req: Option<i64>,
    },
    /// A Spectrasonics product's patches as (folder, name), read from the person's own library files.
    Library {
        product: String,
        #[serde(default)]
        list: Vec<(String, String)>,
        #[serde(default)]
        req: Option<i64>,
    },
    StateSet {
        track: String,
        key: String,
        #[serde(default)]
        ok: Option<bool>,
        #[serde(default)]
        latency: Option<f64>,
    },
    Editor { track: String, key: String, open: bool },
    /// Each metered slot's levels since the last flush (Bridge::flushLevels); a device's Inside window reads its
    /// taps (`k`) from here. Slots are kept raw: their fields come and go with what the slot shows.
    Levels {
        track: String,
        #[serde(default)]
        slots: Vec<Value>,
    },
    Places {
        list: Vec<Place>,
        #[serde(default, rename = "canAdd")]
        can_add: Option<bool>,
        #[serde(default)]
        added: Option<String>,
    },
    /// A song's folder (`songOpen`'s answer).
    Song {
        req: i64,
        project: String,
        folder: String,
        #[serde(default)]
        have: Vec<String>,
        #[serde(default)]
        locked: Option<bool>,
        #[serde(default, rename = "altOf")]
        alt_of: Option<String>,
    },
    /// `songLock`'s answer: whether the project is now locked to this Mac.
    SongLocked { req: i64, locked: bool },
    /// The key a second connection says to be let in for media (`mediaKey`'s answer).
    MediaKey { req: Option<i64>, key: String },
    /// On the media connection, after `mediaAuth`.
    MediaReady,
    /// Native on or off.
    Native {
        on: bool,
        rate: i64,
        #[serde(default)]
        out: Option<NativeOutInfo>,
    },
    NativeOut { out: NativeOutInfo },
    /// The plug-ins Low Latency Monitoring switched off (`nativeLowLatency`'s answer).
    NativeLowLatency {
        #[serde(default)]
        off: Vec<String>,
    },
    NativeRec {
        on: bool,
        #[serde(default)]
        req: Option<i64>,
    },
    NativeTake {
        #[serde(deserialize_with = "num0")]
        start: f64,
        #[serde(deserialize_with = "num0")]
        frames: f64,
        lost: bool,
        /// The disk filled up: the take ended there (recs 17).
        #[serde(default)]
        full: bool,
        /// The take as it was written to disk while recording (a WAV in the app's Takes folder); "" with none.
        #[serde(default)]
        file: String,
        #[serde(default)]
        req: Option<i64>,
    },
    /// An analysis of a project's file (`analyze`'s answer): hits or beats in `at`, else `levels` (float32, base64).
    Analyzed {
        req: i64,
        #[serde(deserialize_with = "num0")]
        frames: f64,
        #[serde(default)]
        at: Option<Vec<f64>>,
        #[serde(default)]
        levels: Option<String>,
        /// For "beats": the tempo, which beat starts the first bar, and how sure (on-beat onsets against the average).
        #[serde(default)]
        bpm: Option<f64>,
        #[serde(default)]
        downbeat: Option<f64>,
        #[serde(default)]
        confidence: Option<f64>,
    },
    /// A piece of the recorded take (`nativeTakeRead`'s answer): float32 little-endian stereo, interleaved, base64.
    NativeTakeData {
        #[serde(deserialize_with = "num0")]
        offset: f64,
        #[serde(deserialize_with = "num0")]
        size: f64,
        data: String,
        #[serde(default)]
        req: Option<i64>,
    },
    /// 20 times a second while it plays (and once when it stops): the playhead in frames at 48 kHz, peaks
    /// (tracks, then Main), files not found (said once each), Main's loudness, dropouts since the last.
    NativeState {
        playing: bool,
        #[serde(deserialize_with = "num0")]
        pos: f64,
        peaks: Vec<f64>,
        #[serde(default)]
        missing: Vec<String>,
        #[serde(default)]
        loud: Option<Loud>,
        #[serde(default)]
        drops: Option<Drops>,
        /// While it plays: the frame heard as this was sent (the output's latency behind `pos`, which is where
        /// rendering got to). None from an older app.
        #[serde(default)]
        heard: Option<f64>,
        /// Once, when a take ended because the disk filled up (recs 17).
        #[serde(default, rename = "recFull")]
        rec_full: bool,
        /// The cue bus's peak (Cue Out, after the cue volume), only while something is cued.
        #[serde(default)]
        cue: Option<f64>,
        /// While a take records (motion rec 26): its loudest sample per 20 ms since the last state, 0-255 of full
        /// scale, oldest first.
        #[serde(default)]
        rec: Vec<u8>,
    },
    Error {
        #[serde(default)]
        code: Option<String>,
        #[serde(default)]
        message: Option<String>,
        #[serde(default, rename = "for")]
        for_: Option<String>,
        #[serde(default)]
        req: Option<i64>,
        #[serde(default)]
        track: Option<String>,
        #[serde(default)]
        key: Option<String>,
    },
    Pong {
        #[serde(default, deserialize_with = "num0_opt")]
        at: Option<f64>,
    },
    /// A media answer on the media connection ([`crate::media`]).
    Media {
        id: u32,
        #[serde(default)]
        result: Option<Value>,
        #[serde(default)]
        error: Option<String>,
        #[serde(default)]
        progress: Option<Value>,
    },
    /// The audio interface (Settings › Audio, the Hardware Interface): devices with their input and output counts,
    /// the one picked, and the open one (`device`, with its buffer) while Native plays through it.
    HwStatus {
        #[serde(default)]
        devices: Vec<HwDevice>,
        #[serde(default)]
        picked: String,
        #[serde(default)]
        open: bool,
        #[serde(default)]
        device: Option<HwDevice>,
        #[serde(default)]
        error: Option<String>,
        /// Frames a take from the interface's inputs moves back by (the app keeps it per interface and buffer).
        #[serde(default, rename = "roundTrip")]
        round_trip: Option<f64>,
        /// Whether `round_trip` was measured by Calibrate, else estimated.
        #[serde(default)]
        measured: bool,
        /// This Mac's name (where the gear is).
        #[serde(default)]
        mac: String,
        /// The MIDI output ports a Hardware Instrument can pick.
        #[serde(default)]
        midi: Vec<String>,
    },
    /// A hardware plug-in's own state: on this Mac or where the gear is, and its MIDI port (`hw` without `op`).
    Hw {
        track: String,
        key: String,
        here: bool,
        #[serde(default)]
        mac: String,
        #[serde(default)]
        instrument: bool,
        #[serde(default)]
        port: String,
    },
    /// A Ping's round trip through the gear in frames (the Delay is set), or why it didn't work.
    HwPing {
        track: String,
        key: String,
        ok: bool,
        #[serde(default, deserialize_with = "num0")]
        frames: f64,
        #[serde(default)]
        error: Option<String>,
    },
    /// Calibrate through the interface is done (`hwCalibrate`): the round trip in frames, or why not.
    HwCalibrated {
        ok: bool,
        #[serde(default, deserialize_with = "num0")]
        frames: f64,
        #[serde(default)]
        error: Option<String>,
    },
    /// Calibrate through the Mac's microphone is done (`nativeMicCalibrate`).
    NativeMicCalibrated {
        ok: bool,
        #[serde(default, deserialize_with = "num0")]
        frames: f64,
        #[serde(default)]
        error: Option<String>,
        #[serde(default)]
        req: Option<i64>,
    },
    /// The MIDI controllers on this computer (after `midiOn`, and whenever they change).
    MidiPorts {
        #[serde(default)]
        ins: Vec<MidiPort>,
        #[serde(default)]
        outs: Vec<MidiPort>,
    },
    /// Whether this client's window owns the MIDI controllers (the newest page that asked, or the last `midiFocus`).
    MidiOwner { mine: bool },
    /// What the controllers played since the last one: `ev` is (port, one complete message), `age` how many ms ago
    /// each came in (the app batches them), so a recording keeps them where they were heard.
    Midi {
        #[serde(default)]
        ev: Vec<(String, Vec<u8>)>,
        #[serde(default)]
        age: Vec<f64>,
        /// While Native plays: the timeline frame the output played when each came in (the engine's `heardAt`), so
        /// a recording lands where it was heard. Null for one that came in stopped; empty from an older app.
        #[serde(default)]
        pos: Vec<Option<f64>>,
    },
    /// Settings › Plug-ins: the formats this computer hosts, those hidden from the picker, plug-in windows in front.
    Settings {
        #[serde(default)]
        formats: Vec<String>,
        #[serde(default)]
        hidden: Vec<String>,
        #[serde(default, rename = "inFront")]
        in_front: bool,
    },
    /// A kind (or a shape) this client doesn't type yet: the raw message.
    #[serde(skip)]
    Unknown(Value),
    /// The connection ended (made by this client, never sent by the app).
    #[serde(skip)]
    Closed,
}

impl ServerMsg {
    /// Parses one text message; one that doesn't match a typed shape comes back as `Unknown`, never lost.
    pub fn parse(text: &str) -> Result<ServerMsg, serde_json::Error> {
        let raw: Value = serde_json::from_str(text)?;
        Ok(match serde_json::from_value::<ServerMsg>(raw.clone()) {
            Ok(m) => m,
            Err(_) => ServerMsg::Unknown(raw),
        })
    }

    /// The request id this answers, when it carries one.
    pub fn req(&self) -> Option<i64> {
        match self {
            ServerMsg::State { req, .. }
            | ServerMsg::Presets { req, .. }
            | ServerMsg::PresetLoaded { req, .. }
            | ServerMsg::Library { req, .. }
            | ServerMsg::NativeRec { req, .. }
            | ServerMsg::NativeTake { req, .. }
            | ServerMsg::NativeMicCalibrated { req, .. }
            | ServerMsg::NativeTakeData { req, .. }
            | ServerMsg::Error { req, .. }
            | ServerMsg::MediaKey { req, .. } => *req,
            ServerMsg::Song { req, .. } | ServerMsg::SongLocked { req, .. } | ServerMsg::Analyzed { req, .. } => Some(*req),
            ServerMsg::Unknown(v) => v.get("req").and_then(Value::as_i64),
            _ => None,
        }
    }
}

/// How a warped clip's render is made in the app (crates/snapshot/src/warp.rs `RenderSpec`).
#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct RenderSpec {
    pub key: String,
    pub blob: String,
    /// Flat (output frame, source frame) pairs.
    pub map: Vec<f64>,
    /// 0 Complex, 1 Repitch, 2 Beats.
    pub mode: u8,
    pub transpose: f64,
    pub formants: bool,
}

/// One slot of a track's plug-in chain, as `chain` sends it.
#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct ChainSlot {
    pub key: String,
    pub plugin: String,
    pub bypass: bool,
    /// Base64 settings, or null for the plug-in's own defaults.
    pub state: Option<String>,
    pub by: String,
    pub params: BTreeMap<String, f64>,
    /// Automation lanes (see docs/dev/agents.md); opaque here.
    pub auto: Value,
    /// A device's modulation (DEV-13): [{output, to, param, depth, base}]; left out when none.
    #[serde(skip_serializing_if = "Value::is_null")]
    pub mods: Value,
}

/// Messages to the app.
#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(tag = "t", rename_all = "camelCase")]
pub enum ClientMsg {
    /// Pairing by the code the app shows (a browser's way); the editor uses [`ClientMsg::Auth`].
    Pair { code: String, name: String },
    /// `mac` = HMAC(token, "client|<app nonce>|<our nonce>").
    Auth { id: String, nonce: String, mac: String },
    /// On the media connection (second socket) as its first message.
    MediaAuth { key: String },
    MediaKey { req: i64 },
    Sleep { on: bool },

    // ---- the app's state and the sign-in session (native/services/AppState.h, SignIn.h; the window's origin only) ----
    /// Every key the app keeps -> `appStateAll {req, values}`.
    AppState { req: i64 },
    /// Sets a key, or removes it with no value -> `appStateSaved {req, ok}`.
    AppStateSet { key: String, value: Option<String>, req: i64 },
    /// Sign-in in the person's browser -> `signedIn {req, error?}` once the browser came back (or "canceled").
    SignIn { supabase: String, key: String, landing: String, req: i64 },
    /// The togeda-bridge://auth link the browser handed this program.
    SignInBack { url: String },
    /// A new access token from the kept refresh token -> `sessionRefreshed {req, error?}`.
    SessionRefresh { req: i64 },

    // ---- plug-ins (types only so far) ----
    Plugins,
    Scan,
    #[serde(rename_all = "camelCase")]
    Chain {
        track: String,
        track_name: String,
        project: String,
        project_name: String,
        rate: f64,
        slots: Vec<ChainSlot>,
    },
    Unchain { track: String },
    /// Asks how many blocks of a print chain missed their moment (outboard gear); answered by `RenderLate`.
    RenderLate { track: String },
    Reload { track: String, key: String },
    Meter {
        track: String,
        key: String,
        on: bool,
        spectrum: bool,
        stereo: bool,
    },
    Params { track: String, key: String },
    /// A parameter by index `i` or by id (one of them).
    Set {
        track: String,
        key: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        i: Option<i64>,
        #[serde(skip_serializing_if = "Option::is_none")]
        id: Option<String>,
        v: f64,
    },
    State {
        track: String,
        key: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        req: Option<i64>,
    },
    SetState {
        track: String,
        key: String,
        data: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        params: Option<BTreeMap<String, f64>>,
    },
    Presets {
        track: String,
        key: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        req: Option<i64>,
    },
    /// A product's library patches -> `library` (needs `can` "library").
    Library { product: String, #[serde(skip_serializing_if = "Option::is_none")] req: Option<i64> },
    /// A library patch into the plug-in that plays (part 1) -> `presetLoaded`, or an `error` for `libraryPatch`.
    LibraryPatch {
        track: String,
        key: String,
        product: String,
        folder: String,
        name: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        req: Option<i64>,
    },
    LoadPreset {
        track: String,
        key: String,
        i: i64,
        #[serde(skip_serializing_if = "Option::is_none")]
        req: Option<i64>,
    },
    /// A device's Inside window (Leo 2026-12-08): the block heard alone (`listen`), the one bypassed with the input
    /// it passes (`bypass`, `through`), the picked one whose inputs are tapped (`pick`); block indices, -1 none.
    /// `tap` sends each block's peak with the slot's levels while the window is open. Only the playing slot.
    Inside {
        track: String,
        key: String,
        listen: i64,
        bypass: i64,
        through: i64,
        pick: i64,
        tap: bool,
    },
    /// A plug-in's own window: opens it, or `close` closes it (a second click on what opened it).
    Editor {
        track: String,
        key: String,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        close: bool,
    },

    // ---- the project's folder ----
    #[serde(rename_all = "camelCase")]
    SongOpen {
        req: i64,
        project: String,
        name: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        alt_of: Option<String>,
        /// The folder the project's .togeda was opened from (the native app opens it in place): it becomes the
        /// project's folder, so exports and commits land there.
        #[serde(skip_serializing_if = "Option::is_none")]
        dir: Option<String>,
    },
    /// The project's picture from its folder's Picture, offered as a token (To Share reads it): answered by
    /// `songPictured {token?, size?}` (none when it isn't there).
    SongPicture { req: i64, project: String, name: String },
    /// Video from Link…: the app downloads the https file `url` into the project folder's Picture as `name`, answered by
    /// `songDownloaded {token, size}` or `{error}`.
    SongDownload { req: i64, project: String, url: String, name: String },
    /// The picture read in the app (Bridge.cpp pictureRead): Share Copy's 720p copy is `read: "copy"`.
    PictureRead(serde_json::Map<String, Value>),
    /// Lock to This Mac on or off for a project that has a folder; answers `songLocked`.
    SongLock { req: i64, project: String, on: bool },
    /// The app's upload queue -> `uploads {req, items}`; the app also sends it whenever an upload moves.
    SongUploads { req: i64 },

    // ---- the native engine (services/NativeEngine.h; web/src/arrange/native.ts (deleted with the web editor)) ----
    NativeOn {
        project: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        buffer: Option<u32>,
        exclusive: bool,
        /// The engine's rate (Audio menu Engine Rate: 44100, 48000, 88200 or 96000); the app's 48 kHz when `None`.
        #[serde(skip_serializing_if = "Option::is_none")]
        rate: Option<u32>,
        /// The output's Core Audio UID (Output Device); the system's output when `None`.
        #[serde(skip_serializing_if = "Option::is_none")]
        device: Option<String>,
    },
    NativeOff,
    NativeBuffer { frames: u32 },
    /// Output Device: an output's UID, "" to follow System Settings; the app answers `nativeOut`.
    NativeDevice { uid: String },
    /// Cue Out (Leo 2026-12-04, G1 + G3 of the cue options): the output pair the cue bus plays on (1 = outputs 3/4,
    /// 0 off), and whether previews and the Click go there instead of Main; the app answers `nativeOut`.
    NativeCue { pair: u32, preview: bool, click: bool },
    /// `snap`: the ESN1 snapshot, base64. `sources`: (engine source id, sha256 or render key). `links`: track id
    /// to engine link (the tracks the window runs plug-ins for).
    NativeSong {
        snap: String,
        sources: Vec<(u32, String)>,
        links: BTreeMap<String, u32>,
        renders: Vec<RenderSpec>,
    },
    /// `count`: Countoff bars before the song plays (recs 2; the engine counts in silence, then plays from `from`).
    NativePlay {
        from: i64,
        bpm: f64,
        num: u32,
        den: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        count: Option<u32>,
    },
    NativeStop,
    NativeLoop { on: bool, start: i64, end: i64 },
    /// A fader (0), pan (1) or send (2 + r) dragged; `i` -1 is Main.
    NativeLive { i: i32, what: u32, v: f64 },
    /// Asks for the audio interface's state ([`ServerMsg::HwStatus`]).
    HwStatus,
    /// The Hardware Interface outboard gear plays through ("" automatic).
    HwPick { id: String },
    /// A hardware plug-in: no `op` asks where its gear is (`hw`), "here" takes the gear to this Mac, "port" sets a
    /// Hardware Instrument's MIDI port, "ping" measures the round trip (`hwPing`).
    Hw {
        track: String,
        key: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        op: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        port: Option<String>,
    },
    /// Calibrate through the interface: a click out of pair `out` into pair `in` (0 is 1-2) through a cable; the app
    /// keeps the round trip for this interface and buffer and answers `hwCalibrated`, then `hwStatus`.
    HwCalibrate { out: u32, #[serde(rename = "in")] inp: u32 },
    /// Calibrate through the Mac's microphone: Native beeps out of the output; answers `nativeMicCalibrated`.
    NativeMicCalibrate { req: i64 },
    /// Asks for the MIDI controllers ([`ServerMsg::MidiPorts`]) and their messages.
    MidiOn,
    /// The track whose instrument plays what the controllers play right away (None: none), as `midiThru`.
    MidiThru { track: Option<String> },
    /// A note heard now on a track's instrument, as a controller's (the piano roll's clicks): note on or off bytes.
    MidiNote { track: String, d: Vec<u8> },
    /// Takes the controllers for this window (it owns their messages and lights).
    MidiFocus,
    /// A controller used (`dir` "in") or given feedback (`dir` "out"), or not.
    MidiSet { port: String, dir: String, on: bool },
    /// The ports a controller file drives (editor_core surface): they play nothing on the `midiThru` track.
    MidiSurface { ports: Vec<String> },
    /// Bytes to a controller (its lights), as `midiOut`; only the window that owns the controllers is heard.
    MidiOut { port: String, d: Vec<u8> },
    /// Hits, beats or levels of a project's file (Analyze.cpp); answers `analyzed`.
    Analyze {
        req: i64,
        project: String,
        hash: String,
        what: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        ch: Option<i32>,
    },
    /// Recording starts (NativeEngine::recordStart): from a track's output (`track`, its engine index), an
    /// interface input pair (`pair`, 0 is In 1-2) or the Mac's microphone (`mic`). Answers `nativeRec`.
    NativeRec {
        req: i64,
        #[serde(skip_serializing_if = "Option::is_none")]
        track: Option<i32>,
        #[serde(skip_serializing_if = "Option::is_none")]
        pair: Option<u32>,
        #[serde(skip_serializing_if = "std::ops::Not::not")]
        mic: bool,
    },
    /// Recording stops; answers `nativeTake` (where it started, its frames, whether audio was lost).
    NativeRecStop { req: i64 },
    /// A piece of the take from byte `offset` (at most 1 MB); answers `nativeTakeData`.
    NativeTakeRead { req: i64, offset: f64 },
    /// The take is kept: the app lets it go.
    NativeTakeDone,

    // ---- Settings (Togeda › Settings…) ----
    /// Asks for [`ServerMsg::Settings`].
    Settings,
    /// A plug-in format listed in the picker or not (answered by `settings`).
    SetFormat { format: String, on: bool },
    /// Plug-in windows kept in front of the editor (answered by `settings`).
    SetInFront { on: bool },
    /// Asks for [`ServerMsg::Places`].
    Places,
    /// The system's folder dialog; its folder becomes a place (answered by `places` with `added`).
    AddPlace,
    RemovePlace { place: String },
    /// A folder in Places: its subfolders and audio files (`path` relative to the place, "" its top); answers
    /// `listing {entries: [{name, dir?, size?}]}`.
    List { req: i64, place: String, path: String },
    /// A file in Places, one chunk (4 MB) from byte `offset`; answers `file {offset, size, data (base64)}`.
    Read { req: i64, place: String, path: String, offset: f64 },
    /// The browser's preview, heard only here (NativeEngine::preview): a file by `hash` (the project's, or one the
    /// app keeps), or a file in Places, from `delay` frames on (48 kHz), from `at` (0..1) of the file. Answers
    /// `nativePreview {frames, rate, peaks}` (peaks: the bar's waveform, 0..255 each).
    NativePreview {
        req: i64,
        #[serde(skip_serializing_if = "Option::is_none")]
        hash: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        place: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        path: Option<String>,
        delay: f64,
        #[serde(skip_serializing_if = "Option::is_none")]
        at: Option<f64>,
    },
    NativePreviewStop,
    /// The preview playing jumps to `at` (0..1) of its file (a click or drag on the preview bar's line).
    NativePreviewSeek { at: f64 },

    // ---- exports the app makes (Bridge.cpp handleExport) ----
    /// The whole body as the editor builds it (editor_core export.rs `run_body`), with `req`: answered by
    /// `exportStarted {job}` (then `exportProgress` and `exportDone` by job) or at once by `exportDone`.
    ExportRun(serde_json::Map<String, Value>),
    /// Render with Plug-in (Bridge.cpp processRun): the body NativeExport's runProcess takes, answered like an export.
    ProcessRun(serde_json::Map<String, Value>),
    /// A text file beside an export (Session info.txt): `project`, `folder` (in Bounced Files), `name`, `text`, `req`
    /// -> `exportNoted {req}`.
    ExportNote(serde_json::Map<String, Value>),
    ExportCancel { job: i64 },
    /// Show in Finder: the file the token names, or with `folder` the folder it's in.
    ExportReveal { token: String, folder: bool },
    /// Files an export wrote that weren't kept (a clip warning's): gone, with an emptied stems folder.
    ExportDiscard { tokens: Vec<String> },
    /// A file only Apple's decoders read (M4A, AAC, ALAC, CAF…), sent a piece at a time (Bridge.cpp audioConvert):
    /// `project`, `job` (0 first), `name`, `offset`, `size`, `data` (base64), `req` -> `audioConverted {job}`, and after
    /// the last piece `audioConverted {job, token, size}`: a 24-bit FLAC read with [`ClientMsg::OpenRead`].
    AudioConvert(serde_json::Map<String, Value>),
    /// A piece of the file an offer's token names, from `offset` -> `openFile {offset, size, data}`.
    OpenRead { req: i64, token: String, offset: f64 },
    NativeFocus { tracks: Vec<String> },
    /// The song's tempo map at the engine's rate, for the plug-ins' beat, tempo and bar: `segs` [frame, quarter,
    /// end quarter (null: none), bpm there, bpm at the end] (a ramp when they differ), `sigs` [quarter, num, den].
    NativeTempo { segs: Vec<(f64, f64, Option<f64>, f64, f64)>, sigs: Vec<(f64, u32, u32)> },
    NativeMono { on: bool },
    /// Click (recs 1): the metronome on the output only; `gain` linear, `sound` 0 Beep, 1 Wood; `onlyRec` only while a
    /// take records.
    NativeClick {
        on: bool,
        #[serde(rename = "onlyRec")]
        only_rec: bool,
        gain: f32,
        sound: u32,
    },
    /// Low Latency Monitoring (recs 4): on `tracks` (the armed one and "master") plug-ins over `max` frames of
    /// latency go off; answered by [`ServerMsg::NativeLowLatency`] with their names.
    NativeLowLatency { on: bool, max: i64, tracks: Vec<String> },
    /// Input monitoring: interface input pair `pair` plays into Main at track `track`'s fader; track -1 is off.
    NativeMonitor { track: i64, pair: i64 },
    NativeLoudReset,
    /// Panic (recs 28): every chain lets go of every note (CC 120, 123 and Sustain off on all channels) and cuts its
    /// plug-ins' tails with its next block.
    Panic,
}

impl ClientMsg {
    pub fn to_text(&self) -> String {
        serde_json::to_string(self).expect("messages serialize")
    }
}

#[cfg(test)]
mod hw_tests {
    use super::*;
    #[test]
    fn interface_pairs() {
        let m = ServerMsg::parse(r#"{"t":"hwStatus","devices":[{"id":"a","name":"Mac","ins":2,"outs":2},{"id":"b","name":"UAD","ins":8,"outs":8}],"picked":"b","open":false,"mac":"x","midi":[]}"#).unwrap();
        assert_eq!(m.input_pairs(), Some(4));
        assert_eq!(ClientMsg::HwStatus.to_text(), r#"{"t":"hwStatus"}"#);
        assert_eq!(ClientMsg::Hw { track: "t".into(), key: "k".into(), op: Some("port".into()), port: Some("IAC".into()) }.to_text(), r#"{"t":"hw","track":"t","key":"k","op":"port","port":"IAC"}"#);
        assert_eq!(ClientMsg::Hw { track: "t".into(), key: "k".into(), op: None, port: None }.to_text(), r#"{"t":"hw","track":"t","key":"k"}"#);
        assert!(matches!(ServerMsg::parse(r#"{"t":"hw","track":"t","key":"k","here":false,"mac":"Studio","instrument":true,"port":""}"#).unwrap(), ServerMsg::Hw { here: false, instrument: true, .. }));
        assert!(matches!(ServerMsg::parse(r#"{"t":"hwPing","track":"t","key":"k","ok":true,"frames":96}"#).unwrap(), ServerMsg::HwPing { ok: true, frames, .. } if frames == 96.0));
        assert_eq!(ClientMsg::AppState { req: 2 }.to_text(), r#"{"t":"appState","req":2}"#);
        assert_eq!(ClientMsg::AppStateSet { key: "k".into(), value: None, req: 3 }.to_text(), r#"{"t":"appStateSet","key":"k","value":null,"req":3}"#);
        assert_eq!(ClientMsg::SignInBack { url: "togeda-bridge://auth?code=1".into() }.to_text(), r#"{"t":"signInBack","url":"togeda-bridge://auth?code=1"}"#);
        assert_eq!(ClientMsg::SessionRefresh { req: 4 }.to_text(), r#"{"t":"sessionRefresh","req":4}"#);
        assert_eq!(ServerMsg::parse(r#"{"t":"signedIn","req":9,"error":"canceled"}"#).unwrap().req(), Some(9));
        assert_eq!(ClientMsg::HwCalibrate { out: 0, inp: 1 }.to_text(), r#"{"t":"hwCalibrate","out":0,"in":1}"#);
        assert_eq!(ClientMsg::NativeMicCalibrate { req: 5 }.to_text(), r#"{"t":"nativeMicCalibrate","req":5}"#);
        let m = ServerMsg::parse(r#"{"t":"nativeMicCalibrated","ok":true,"frames":312,"req":5}"#).unwrap();
        assert!(matches!(m, ServerMsg::NativeMicCalibrated { ok: true, frames, req: Some(5), .. } if frames == 312.0));
        assert_eq!(m.req(), Some(5));
    }
    #[test]
    fn midi_messages_come_with_their_age() {
        let m = ServerMsg::parse(r#"{"t":"midi","ev":[["Keys",[144,60,100]],["Keys",[128,60,0]]],"age":[12.5,3.0]}"#).unwrap();
        assert_eq!(m, ServerMsg::Midi { ev: vec![("Keys".into(), vec![144, 60, 100]), ("Keys".into(), vec![128, 60, 0])], age: vec![12.5, 3.0], pos: vec![] });
        let ServerMsg::Midi { pos, .. } = ServerMsg::parse(r#"{"t":"midi","ev":[],"age":[1,2],"pos":[4800.5,null]}"#).unwrap() else { panic!() };
        assert_eq!(pos, vec![Some(4800.5), None]);
        assert_eq!(ClientMsg::NativeTempo { segs: vec![(0.0, 0.0, None, 120.0, 120.0)], sigs: vec![(0.0, 6, 8)] }.to_text(),
                   r#"{"t":"nativeTempo","segs":[[0.0,0.0,null,120.0,120.0]],"sigs":[[0.0,6,8]]}"#);
        // An older app sends no ages.
        let ServerMsg::Midi { age, .. } = ServerMsg::parse(r#"{"t":"midi","ev":[]}"#).unwrap() else { panic!() };
        assert!(age.is_empty());
        assert_eq!(ServerMsg::parse(r#"{"t":"midiOwner","mine":true}"#).unwrap(), ServerMsg::MidiOwner { mine: true });
    }
    #[test]
    fn midi_ports_and_picks() {
        let m = ServerMsg::parse(r#"{"t":"midiPorts","ins":[{"name":"Push 3","on":true,"open":true}],"outs":[{"name":"Push 3","on":false,"open":false,"error":"busy"}]}"#).unwrap();
        let ServerMsg::MidiPorts { ins, outs } = m else { panic!("{m:?}") };
        assert_eq!((ins[0].name.as_str(), ins[0].on, outs[0].error.as_deref()), ("Push 3", true, Some("busy")));
        assert_eq!(ClientMsg::MidiSet { port: "Push 3".into(), dir: "in".into(), on: false }.to_text(), r#"{"t":"midiSet","port":"Push 3","dir":"in","on":false}"#);
        assert_eq!(ClientMsg::HwPick { id: String::new() }.to_text(), r#"{"t":"hwPick","id":""}"#);
        assert_eq!(ClientMsg::SetFormat { format: "VST3".into(), on: false }.to_text(), r#"{"t":"setFormat","format":"VST3","on":false}"#);
        assert_eq!(ClientMsg::RemovePlace { place: "p1".into() }.to_text(), r#"{"t":"removePlace","place":"p1"}"#);
        assert_eq!(ClientMsg::List { req: 1, place: "p1".into(), path: "Kicks".into() }.to_text(), r#"{"t":"list","req":1,"place":"p1","path":"Kicks"}"#);
        assert_eq!(ClientMsg::Read { req: 2, place: "p1".into(), path: "a.wav".into(), offset: 0.0 }.to_text(), r#"{"t":"read","req":2,"place":"p1","path":"a.wav","offset":0.0}"#);
        assert_eq!(ClientMsg::NativePreview { req: 3, hash: Some("ab".into()), place: None, path: None, delay: 0.0, at: None }.to_text(), r#"{"t":"nativePreview","req":3,"hash":"ab","delay":0.0}"#);
        assert_eq!(ClientMsg::NativePreviewStop.to_text(), r#"{"t":"nativePreviewStop"}"#);
        assert_eq!(ClientMsg::NativePreviewSeek { at: 0.5 }.to_text(), r#"{"t":"nativePreviewSeek","at":0.5}"#);
        let m = ServerMsg::parse(r#"{"t":"settings","formats":["AU","VST3"],"hidden":["VST3"],"inFront":true}"#).unwrap();
        assert_eq!(m, ServerMsg::Settings { formats: vec!["AU".into(), "VST3".into()], hidden: vec!["VST3".into()], in_front: true });
        assert_eq!(ClientMsg::MidiOn.to_text(), r#"{"t":"midiOn"}"#);
        assert_eq!(ClientMsg::MidiSurface { ports: vec!["o11".into()] }.to_text(), r#"{"t":"midiSurface","ports":["o11"]}"#);
        assert_eq!(ClientMsg::MidiOut { port: "o11".into(), d: vec![158, 36, 53] }.to_text(), r#"{"t":"midiOut","port":"o11","d":[158,36,53]}"#);
        assert_eq!(ClientMsg::MidiFocus.to_text(), r#"{"t":"midiFocus"}"#);
        assert_eq!(ClientMsg::MidiThru { track: Some("t1".into()) }.to_text(), r#"{"t":"midiThru","track":"t1"}"#);
        assert_eq!(ClientMsg::MidiThru { track: None }.to_text(), r#"{"t":"midiThru","track":null}"#);
        assert_eq!(ClientMsg::MidiNote { track: "t1".into(), d: vec![0x90, 60, 100] }.to_text(), r#"{"t":"midiNote","track":"t1","d":[144,60,100]}"#);
        let mut m = serde_json::Map::new();
        m.insert("req".into(), 4.into());
        assert_eq!(ClientMsg::ExportRun(m.clone()).to_text(), r#"{"t":"exportRun","req":4}"#);
        assert_eq!(ClientMsg::ProcessRun(m.clone()).to_text(), r#"{"t":"processRun","req":4}"#);
        assert_eq!(ClientMsg::ExportNote(m.clone()).to_text(), r#"{"t":"exportNote","req":4}"#);
        assert_eq!(ClientMsg::AudioConvert(m).to_text(), r#"{"t":"audioConvert","req":4}"#);
        assert_eq!(ClientMsg::OpenRead { req: 7, token: "ab".into(), offset: 0.0 }.to_text(), r#"{"t":"openRead","req":7,"token":"ab","offset":0.0}"#);
        assert_eq!(ClientMsg::SongPicture { req: 5, project: "p".into(), name: "Ep3.mov".into() }.to_text(), r#"{"t":"songPicture","req":5,"project":"p","name":"Ep3.mov"}"#);
        assert_eq!(ClientMsg::SongDownload { req: 6, project: "p".into(), url: "https://x/a.mov".into(), name: "a.mov".into() }.to_text(),
            r#"{"t":"songDownload","req":6,"project":"p","url":"https://x/a.mov","name":"a.mov"}"#);
    }
    #[test]
    fn click_and_low_latency_messages() {
        assert_eq!(ClientMsg::NativePlay { from: 0, bpm: 120.0, num: 4, den: 4, count: None }.to_text(), r#"{"t":"nativePlay","from":0,"bpm":120.0,"num":4,"den":4}"#);
        assert_eq!(ClientMsg::NativePlay { from: 0, bpm: 120.0, num: 4, den: 4, count: Some(2) }.to_text(), r#"{"t":"nativePlay","from":0,"bpm":120.0,"num":4,"den":4,"count":2}"#);
        assert_eq!(ClientMsg::NativeClick { on: true, only_rec: false, gain: 0.5, sound: 1 }.to_text(), r#"{"t":"nativeClick","on":true,"onlyRec":false,"gain":0.5,"sound":1}"#);
        assert_eq!(ClientMsg::NativeCue { pair: 1, preview: true, click: false }.to_text(), r#"{"t":"nativeCue","pair":1,"preview":true,"click":false}"#);
        let ServerMsg::NativeOut { out } = ServerMsg::parse(r#"{"t":"nativeOut","out":{"buffer":256,"min":32,"max":4096,"rate":48000,"deviceMs":1,"device":"X","channels":4,"cuePair":1}}"#).unwrap() else { panic!() };
        assert_eq!((out.channels, out.cue_pair), (4, 1));
        let ServerMsg::NativeState { cue, .. } = ServerMsg::parse(r#"{"t":"nativeState","playing":true,"pos":0,"peaks":[],"cue":0.5}"#).unwrap() else { panic!() };
        assert_eq!(cue, Some(0.5));
        assert_eq!(ClientMsg::NativeLowLatency { on: true, max: 240, tracks: vec!["t1".into(), "master".into()] }.to_text(),
                   r#"{"t":"nativeLowLatency","on":true,"max":240,"tracks":["t1","master"]}"#);
        assert_eq!(ServerMsg::parse(r#"{"t":"nativeLowLatency","off":["Delay"]}"#).unwrap(), ServerMsg::NativeLowLatency { off: vec!["Delay".into()] });
    }
    #[test]
    fn recording_messages() {
        assert_eq!(ClientMsg::NativeRec { req: 3, track: None, pair: Some(1), mic: false }.to_text(), r#"{"t":"nativeRec","req":3,"pair":1}"#);
        assert_eq!(ClientMsg::NativeRec { req: 4, track: None, pair: None, mic: true }.to_text(), r#"{"t":"nativeRec","req":4,"mic":true}"#);
        assert_eq!(ClientMsg::NativeTakeRead { req: 5, offset: 0.0 }.to_text(), r#"{"t":"nativeTakeRead","req":5,"offset":0.0}"#);
        let m = ServerMsg::parse(r#"{"t":"nativeTakeData","offset":0,"size":8,"data":"AACAPwAAgL8=","req":5}"#).unwrap();
        assert_eq!(m.req(), Some(5));
        assert!(matches!(m, ServerMsg::NativeTakeData { size, .. } if size == 8.0));
    }
}
