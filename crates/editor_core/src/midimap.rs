//! MIDI Map mode (web arrange/midi/{decode,control,targets}.ts; Leo 2026-10-28, as Live's): click a control, move a
//! knob, fader or button on a controller, and it's mapped. This is the part that draws nothing and talks to no
//! window: decoding a controller's messages, the mappings and their saving, learning, takeover for faders that aren't
//! where the target is, endless encoders, and what a mapping moves through a [`Host`] (the window makes one).
//!
//! Mappings are the person's own: those to things in one project are kept under that project's id, those to things
//! every project has ([`is_global`]: Play, Stop, Loop, Main's volume, the selected track's controls) with the person,
//! all in one file in their config folder ([`Store`]); never in the project, so they never move a collaborator's
//! controller. Every value is 0..1 in the control's own travel.
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;

/// The kinds of message a control sends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind { Cc, Note, Pb }
impl Kind {
    fn id(self) -> &'static str { match self { Kind::Cc => "cc", Kind::Note => "note", Kind::Pb => "pb" } }
    fn from(s: &str) -> Option<Kind> { Some(match s { "cc" => Kind::Cc, "note" => Kind::Note, "pb" => Kind::Pb, _ => return None }) }
}

/// A controller's knob, fader, button or pad: the port (by name), the kind of message, its channel and number.
#[derive(Clone, Debug, PartialEq)]
pub struct Src {
    pub port: String,
    pub kind: Kind,
    pub ch: u8,
    pub n: u8,
    /// A 14-bit CC fader: CC n carries the top 7 bits and CC n+32 the rest.
    pub hi: bool,
}
impl Src {
    pub fn same(&self, port: &str, kind: Kind, ch: u8, n: u8) -> bool { self.port == port && self.kind == kind && self.ch == ch && self.n == n }
    /// Two sources that can't both be mapped: the same control, or a 14-bit fader's other byte.
    pub fn clashes(&self, o: &Src) -> bool {
        if self.same(&o.port, o.kind, o.ch, o.n) { return true; }
        if self.kind != Kind::Cc || o.kind != Kind::Cc || self.port != o.port || self.ch != o.ch { return false; }
        (self.hi && self.n + 32 == o.n) || (o.hi && o.n + 32 == self.n)
    }
}

/// One complete message. `v` is 0..127 (Pitch Bend 0..16383); `on` a press (note on, or a CC at 64 and up).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Msg { pub kind: Kind, pub ch: u8, pub n: u8, pub v: u16, pub on: bool }

pub fn decode(d: &[u8]) -> Option<Msg> {
    if d.len() < 2 { return None; }
    let (s, a, b) = (d[0], d[1], d.get(2).copied().unwrap_or(0));
    let ch = s & 15;
    match s & 0xf0 {
        0x90 => Some(Msg { kind: Kind::Note, ch, n: a, v: b as u16, on: b > 0 }),
        0x80 => Some(Msg { kind: Kind::Note, ch, n: a, v: 0, on: false }),
        0xb0 if d.len() >= 3 => Some(Msg { kind: Kind::Cc, ch, n: a, v: b as u16, on: b >= 64 }),
        0xe0 if d.len() >= 3 => Some(Msg { kind: Kind::Pb, ch, n: 0, v: a as u16 | ((b as u16) << 7), on: true }),
        _ => None,
    }
}

const NOTES: [&str; 12] = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];
/// C3 is note 60, as in Live.
pub fn note_name(n: u8) -> String { format!("{}{}", NOTES[(n % 12) as usize], (n / 12) as i32 - 2) }

/// What the mapping list says of a control: "CC 21 · Ch 1" (`short`: "CC 21").
pub fn src_text(s: &Src, short: bool) -> String {
    let what = match s.kind {
        Kind::Cc => format!("CC {}", s.n),
        Kind::Note => format!("{}{}", if short { "" } else { "Note " }, note_name(s.n)),
        Kind::Pb => (if short { "PB" } else { "Pitch Bend" }).to_string(),
    };
    if short { what } else { format!("{what}{} · Ch {}", if s.hi { " (14-bit)" } else { "" }, s.ch + 1) }
}

/// What a mapped control says on itself in Map mode, as Live writes it: channel, then the message ("1/CC 21",
/// "1/N 36", "1/PB").
pub fn on_control(s: &Src) -> String {
    let what = match s.kind { Kind::Cc => format!("CC {}", s.n), Kind::Note => format!("N {}", s.n), Kind::Pb => "PB".to_string() };
    format!("{}/{what}", s.ch + 1)
}

/// The Mapping Browser's Control column: "CC 21", "Note 36", "Pitch Bend" (a 14-bit fader: "CC 7 (14-bit)").
pub fn control_col(s: &Src) -> String {
    match s.kind {
        Kind::Cc => format!("CC {}{}", s.n, if s.hi { " (14-bit)" } else { "" }),
        Kind::Note => format!("Note {}", s.n),
        Kind::Pb => "Pitch Bend".to_string(),
    }
}

/// How a CC knob counts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KnobMode { Auto, Abs, Rel2c, RelBin, RelSign }
pub const KNOB_MODES: [KnobMode; 5] = [KnobMode::Auto, KnobMode::Abs, KnobMode::Rel2c, KnobMode::RelBin, KnobMode::RelSign];
impl KnobMode {
    pub fn id(self) -> &'static str { match self { KnobMode::Auto => "auto", KnobMode::Abs => "abs", KnobMode::Rel2c => "rel2c", KnobMode::RelBin => "relbin", KnobMode::RelSign => "relsign" } }
    pub fn from(s: &str) -> Option<KnobMode> { KNOB_MODES.into_iter().find(|m| m.id() == s) }
    pub fn label(self) -> &'static str {
        match self {
            KnobMode::Auto => "Auto", KnobMode::Abs => "Absolute", KnobMode::Rel2c => "Relative (Two's Complement)",
            KnobMode::RelBin => "Relative (Binary Offset)", KnobMode::RelSign => "Relative (Signed Bit)",
        }
    }
}
/// An endless encoder's step, in 127ths (0: no move).
pub fn rel_step(mode: KnobMode, v: i32) -> i32 {
    match mode {
        KnobMode::RelBin => v - 64,
        KnobMode::RelSign => if v == 64 { 0 } else if v < 64 { v } else { -(v - 64) },
        _ => if v < 64 { v } else { v - 128 },
    }
}
/// Endless encoders send the same small step again and again; a knob with an end only sends a value when it changes.
/// A value that comes three times in a row means an encoder, and the values seen say how it counts. None: not sure.
pub fn detect_knob(seen: &[i32]) -> Option<KnobMode> {
    let last: Vec<i32> = seen.iter().rev().take(3).copied().collect();
    if last.len() < 3 || last.iter().any(|v| *v != last[0]) || last[0] == 0 || last[0] == 64 { return None; }
    let has = |lo: i32, hi: i32| seen.iter().any(|v| *v >= lo && *v <= hi);
    if has(113, 127) { return Some(KnobMode::Rel2c); }
    if has(49, 63) { return Some(KnobMode::RelBin); }
    if has(65, 79) { return Some(if has(1, 15) { KnobMode::RelSign } else { KnobMode::RelBin }); }
    if has(1, 15) { return Some(KnobMode::Rel2c); }
    None
}

/// What a knob that isn't where its target is does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Takeover { Pickup, Scale, None }
pub const TAKEOVERS: [Takeover; 3] = [Takeover::Pickup, Takeover::Scale, Takeover::None];
impl Takeover {
    pub fn id(self) -> &'static str { match self { Takeover::Pickup => "pickup", Takeover::Scale => "scale", Takeover::None => "none" } }
    pub fn from(s: &str) -> Option<Takeover> { TAKEOVERS.into_iter().find(|t| t.id() == s) }
    pub fn label(self) -> &'static str { match self { Takeover::Pickup => "Pickup", Takeover::Scale => "Scale", Takeover::None => "None" } }
}

/// One mapping: a control, what it moves (a target key), the part of the target's travel it covers (min above max
/// turns it backwards), takeover and knob type.
#[derive(Clone, Debug, PartialEq)]
pub struct Mapping { pub id: String, pub src: Src, pub target: String, pub min: f64, pub max: f64, pub takeover: Takeover, pub knob: KnobMode }

/// What a target is: cont (a knob or fader), toggle (on or off) or trigger (a press does something).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TKind { Cont, Toggle, Trigger }

/// Targets in every project (saved with the person); the rest name things in one project.
pub fn is_global(key: &str) -> bool { matches!(key, "play" | "stop" | "loop" | "vol:master") || key.starts_with("sel:") }

/// What a mapping moves: the window implements it over its mixer, transport and plug-ins.
pub trait Host {
    /// The target's kind, or None when it's gone (a deleted track).
    fn kind(&self, key: &str) -> Option<TKind>;
    /// 0..1 (toggles and triggers: 0 or 1).
    fn get(&self, key: &str) -> f64;
    /// cont: `commit` false while it moves, then once with true. toggle and trigger: a press (`commit` true).
    fn set(&mut self, key: &str, v: f64, commit: bool);
    /// Whether this person can change the project (a viewer maps only what every project has).
    fn can_edit(&self) -> bool;
}

const TOL: f64 = 1.5 / 127.0;
/// A control still for this long has been let go: its move is committed.
const COMMIT_MS: f64 = 400.0;
pub const MAX_MAPPINGS: usize = 512;

#[derive(Default)]
struct Run {
    picked: bool,
    prev: Option<f64>,
    last_set: Option<f64>,
    seen: Vec<i32>,
    msb: Option<u16>,
    /// The value a move still has to commit, and when the control last moved it.
    pending: Option<(f64, f64)>,
    down: bool,
    moved_at: f64,
}

/// What a message turned out to be.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Handled {
    /// Moved or pressed what a mapping says.
    Mapped,
    /// Became the mapping of the control being learned.
    Learned,
    /// Nothing mapped: it is for playing (notes, controllers, pitch bend).
    Played,
}

#[derive(Default)]
pub struct MidiMap {
    pub mappings: Vec<Mapping>,
    /// MIDI Map mode is on.
    pub on: bool,
    /// The control clicked in Map mode, waiting for a controller to move: a target key.
    pub learning: Option<String>,
    /// The last mapping a controller moved, for the list.
    pub last_hit: Option<String>,
    runs: HashMap<String, Run>,
    /// Moves whose mapping was edited, replaced or deleted before they were committed: (target, value, when it last
    /// moved). They still commit (one write) so the live value never stays set without reaching the project.
    orphans: Vec<(String, f64, f64)>,
    seq: u64,
}

impl MidiMap {
    pub fn new(mappings: Vec<Mapping>) -> MidiMap { MidiMap { mappings, ..Default::default() } }
    pub fn for_target(&self, key: &str) -> Option<&Mapping> { self.mappings.iter().find(|m| m.target == key) }
    pub fn set_on(&mut self, on: bool) { self.on = on; self.learning = None; }
    /// Starts learning `key` (None: stops). A viewer learns only what every project has.
    pub fn learn(&mut self, key: Option<&str>, host: &dyn Host) {
        self.learning = match key {
            Some(k) if host.kind(k).is_some() && (is_global(k) || host.can_edit()) => Some(k.to_string()),
            _ => None,
        };
    }
    /// Forgets a mapping's run (takeover, encoder history), but a move it still has to commit goes on to commit.
    fn drop_run(&mut self, id: &str) {
        let Some(r) = self.runs.remove(id) else { return };
        let Some((v, at)) = r.pending else { return };
        if let Some(m) = self.mappings.iter().find(|m| m.id == id) { self.orphans.push((m.target.clone(), v, at)); }
    }
    pub fn update(&mut self, id: &str, f: impl FnOnce(&mut Mapping)) -> bool {
        if !self.mappings.iter().any(|m| m.id == id) { return false; }
        self.drop_run(id); // while the mapping still names its target
        let m = self.mappings.iter_mut().find(|m| m.id == id).unwrap();
        f(m);
        m.min = m.min.clamp(0.0, 1.0);
        m.max = m.max.clamp(0.0, 1.0);
        true
    }
    pub fn remove(&mut self, id: &str) -> bool {
        self.drop_run(id);
        let n = self.mappings.len();
        self.mappings.retain(|m| m.id != id);
        self.mappings.len() != n
    }
    /// The controls that move something now: messages from them are not for playing.
    pub fn sources(&self) -> Vec<Src> { self.mappings.iter().map(|m| m.src.clone()).collect() }

    fn add(&mut self, key: &str, src: Src) {
        // One control moves one thing, and one thing has one control (as in Live). A 14-bit fader owns both its bytes.
        let gone: Vec<String> = self.mappings.iter().filter(|m| m.src.clashes(&src) || m.target == key).map(|m| m.id.clone()).collect();
        for id in &gone { self.drop_run(id); }
        self.mappings.retain(|m| !gone.contains(&m.id));
        self.seq += 1;
        let id = format!("{:x}{:x}", (crate::midi::now_ms() as u64) & 0xffff_ffff, self.seq);
        self.mappings.push(Mapping { id: id.clone(), src, target: key.to_string(), min: 0.0, max: 1.0, takeover: Takeover::Pickup, knob: KnobMode::Auto });
        if self.mappings.len() > MAX_MAPPINGS { let id = self.mappings[0].id.clone(); self.drop_run(&id); self.mappings.remove(0); }
        self.last_hit = Some(id);
    }

    /// A message from `port` at `now` (ms, the editor's clock).
    pub fn message(&mut self, port: &str, d: &[u8], now: f64, host: &mut dyn Host) -> Handled {
        let Some(msg) = decode(d) else { return Handled::Played };
        // A 14-bit fader's bottom half: CC 32..63 after its top half.
        if msg.kind == Kind::Cc && (32..64).contains(&msg.n) {
            let hi = self.mappings.iter().find(|m| m.src.hi && m.src.kind == Kind::Cc && m.src.port == port && m.src.ch == msg.ch && m.src.n == msg.n - 32).map(|m| m.id.clone());
            if let Some(id) = hi {
                // A control being mapped to something else isn't moved by it: both bytes go to learning first.
                let learning = self.on && self.learning.is_some();
                if !learning {
                    let msb = self.runs.entry(id.clone()).or_default().msb;
                    if let Some(msb) = msb {
                        let m = self.mappings.iter().find(|m| m.id == id).cloned().unwrap();
                        self.apply(&m, (((msb as u32) << 7) | msg.v as u32) as f64 / 16383.0, msg.on, msg.v as i32, now, host);
                    }
                    return Handled::Mapped;
                }
            }
        }
        if self.on {
            if let Some(key) = self.learning.clone() {
                if !msg.on && msg.kind == Kind::Note { return Handled::Learned; } // a note's release doesn't map
                let src = Src { port: port.to_string(), kind: msg.kind, ch: msg.ch, n: msg.n, hi: false };
                // A 14-bit pair: CC n+32 right after CC n while learning.
                let just = self.mappings.iter().find(|m| m.target == key).cloned();
                if let Some(j) = &just {
                    if msg.kind == Kind::Cc && (32..64).contains(&msg.n) && j.src.kind == Kind::Cc && j.src.port == port && j.src.ch == msg.ch && j.src.n == msg.n - 32 {
                        if !j.src.hi {
                            let mut s = j.src.clone();
                            s.hi = true;
                            // CC n+32 is this fader's now: a mapping of its own on it is replaced.
                            let gone: Vec<String> = self.mappings.iter().filter(|m| m.id != j.id && m.src.clashes(&s)).map(|m| m.id.clone()).collect();
                            for id in &gone { self.drop_run(id); }
                            self.mappings.retain(|m| !gone.contains(&m.id));
                            if let Some(m) = self.mappings.iter_mut().find(|m| m.id == j.id) { m.src.hi = true; }
                        }
                        return Handled::Learned;
                    }
                    if j.src.same(port, msg.kind, msg.ch, msg.n) { return Handled::Learned; }
                }
                self.add(&key, src);
                return Handled::Learned;
            }
        }
        let mut mapped = false;
        let hits: Vec<Mapping> = self.mappings.iter().filter(|m| m.src.same(port, msg.kind, msg.ch, msg.n)).cloned().collect();
        for m in hits {
            mapped = true;
            if m.src.hi && msg.kind == Kind::Cc {
                self.runs.entry(m.id.clone()).or_default().msb = Some(msg.v);
                self.apply(&m, ((msg.v as u32) << 7) as f64 / 16383.0, msg.on, msg.v as i32, now, host);
                continue;
            }
            let x = if msg.kind == Kind::Pb { msg.v as f64 / 16383.0 } else { msg.v as f64 / 127.0 };
            self.apply(&m, x, msg.on, msg.v as i32, now, host);
        }
        if mapped || self.on { Handled::Mapped } else { Handled::Played }
    }

    /// x: the control's position 0..1; raw: its 7-bit value (encoders count steps in it).
    fn apply(&mut self, m: &Mapping, x: f64, mut on: bool, raw: i32, now: f64, host: &mut dyn Host) {
        let Some(kind) = host.kind(&m.target) else { return };
        let allowed = is_global(&m.target) || host.can_edit();
        let r = self.runs.entry(m.id.clone()).or_default();
        r.moved_at = now;
        self.last_hit = Some(m.id.clone());
        let r = self.runs.get_mut(&m.id).unwrap();
        if kind != TKind::Cont {
            // A press: a note on, or a CC rising through 64 (a button's release sends 0).
            let was = r.down;
            // Pitch Bend has no release of its own: it's pressed in the upper quarter of its travel.
            if m.src.kind == Kind::Pb { on = x > 0.75; }
            r.down = on;
            if on && !was && allowed { host.set(&m.target, 1.0, true); }
            return;
        }
        if !allowed { return; }
        let (lo, hi, span) = (m.min.min(m.max), m.min.max(m.max), m.max - m.min);
        let cur = host.get(&m.target);
        if m.src.kind == Kind::Note {
            if !on { return; }
            let to = if (cur - m.max).abs() < (cur - m.min).abs() { m.min } else { m.max };
            return Self::step(r, &m.target, to, true, now, host);
        }
        // Endless encoders: steps from where the target is.
        let mut mode = m.knob;
        if mode == KnobMode::Auto && m.src.kind == Kind::Cc && !m.src.hi {
            r.seen.push(raw);
            if r.seen.len() > 8 { r.seen.remove(0); }
            if let Some(found) = detect_knob(&r.seen) {
                mode = found;
                if let Some(mm) = self.mappings.iter_mut().find(|x| x.id == m.id) { mm.knob = found; }
            }
        }
        let r = self.runs.get_mut(&m.id).unwrap();
        if mode != KnobMode::Auto && mode != KnobMode::Abs && m.src.kind == Kind::Cc {
            let step = rel_step(mode, raw) as f64 / 127.0;
            let sign = if span == 0.0 { 1.0 } else { span.signum() };
            return Self::step(r, &m.target, (cur + step * sign).clamp(lo, hi), false, now, host);
        }
        let want = m.min + span * x;
        // Takeover: a knob that isn't where the target is doesn't make it jump.
        if r.last_set.is_some_and(|l| (cur - l).abs() > TOL) { r.picked = false; } // moved elsewhere since
        if !r.picked && m.takeover != Takeover::None && (want - cur).abs() > TOL * span.abs().max(0.05) {
            let prev_t = r.prev.map(|p| m.min + span * p);
            r.prev = Some(x);
            let Some(prev_t) = prev_t else { return };
            if (prev_t - cur) * (want - cur) > 0.0 {
                if m.takeover == Takeover::Pickup { return; } // not crossed yet
                // Scale: move toward the knob, so both meet at the end of its travel.
                let room = if want > prev_t { hi - prev_t } else { prev_t - lo };
                if room <= 1e-6 { return; }
                let next = cur + (want - prev_t) * ((if want > prev_t { hi - cur } else { cur - lo }) / room);
                return Self::step(r, &m.target, next.clamp(lo, hi), false, now, host);
            }
        }
        r.picked = true;
        r.prev = Some(x);
        Self::step(r, &m.target, want.clamp(lo, hi), false, now, host);
    }

    fn step(r: &mut Run, key: &str, v: f64, once: bool, now: f64, host: &mut dyn Host) {
        r.last_set = Some(v);
        host.set(key, v, once);
        r.pending = if once { None } else { Some((v, now)) };
    }

    /// Called every frame: a control that has been still for a moment is let go, so its move is committed (one write).
    pub fn tick(&mut self, now: f64, host: &mut dyn Host) {
        let due: Vec<(String, String, f64)> = self.mappings.iter()
            .filter_map(|m| self.runs.get(&m.id).and_then(|r| r.pending.filter(|(_, at)| now - at >= COMMIT_MS).map(|(v, _)| (m.id.clone(), m.target.clone(), v))))
            .collect();
        for (id, key, v) in due {
            // The value the target held for this move, read before the commit: a `sel:` target names another track once
            // it is let go, and what that one holds says nothing about this run.
            let held = host.get(&key);
            host.set(&key, v, true);
            if let Some(r) = self.runs.get_mut(&id) { r.pending = None; r.last_set = Some(held); }
        }
        let (due, wait): (Vec<_>, Vec<_>) = std::mem::take(&mut self.orphans).into_iter().partition(|o| now - o.2 >= COMMIT_MS);
        self.orphans = wait;
        for (key, v, _) in due { host.set(&key, v, true); }
    }
    /// Whether a move waits for its commit (the window keeps asking for frames meanwhile).
    pub fn settling(&self) -> bool { !self.orphans.is_empty() || self.runs.values().any(|r| r.pending.is_some()) }

    /// Settles every move now (Map mode closes, the project changes).
    pub fn flush(&mut self, host: &mut dyn Host) { self.tick(f64::INFINITY, host); }
}

// ---------- saving ----------

fn src_json(s: &Src) -> Value {
    let mut v = json!({ "port": s.port, "kind": s.kind.id(), "ch": s.ch, "n": s.n });
    if s.hi { v["hi"] = json!(true); }
    v
}
fn mapping_json(m: &Mapping) -> Value {
    json!({ "id": m.id, "src": src_json(&m.src), "target": m.target, "min": m.min, "max": m.max, "takeover": m.takeover.id(), "knob": m.knob.id() })
}
/// A saved mapping, checked: one that doesn't match is left out (the file is the person's, but may be edited or old).
fn read_mapping(v: &Value) -> Option<Mapping> {
    let s = v.get("src")?;
    let unit = |k: &str| v.get(k).and_then(Value::as_f64).filter(|x| (0.0..=1.0).contains(x));
    let int = |x: &Value, k: &str, hi: u64| x.get(k).and_then(Value::as_u64).filter(|n| *n <= hi);
    let port = s.get("port")?.as_str()?;
    let (id, target) = (v.get("id")?.as_str()?, v.get("target")?.as_str()?);
    if port.len() > 300 || id.len() > 40 || target.len() > 400 { return None; }
    Some(Mapping {
        id: id.to_string(),
        src: Src { port: port.to_string(), kind: Kind::from(s.get("kind")?.as_str()?)?, ch: int(s, "ch", 15)? as u8, n: int(s, "n", 127)? as u8, hi: s.get("hi").and_then(Value::as_bool).unwrap_or(false) },
        target: target.to_string(),
        min: unit("min")?, max: unit("max")?,
        takeover: Takeover::from(v.get("takeover")?.as_str()?)?,
        knob: KnobMode::from(v.get("knob")?.as_str()?)?,
    })
}

/// Everything a person has mapped: what every project has, and each project's own by its id.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Store { pub global: Vec<Mapping>, pub projects: BTreeMap<String, Vec<Mapping>> }
impl Store {
    pub fn parse(text: &str) -> Store {
        let Ok(v) = serde_json::from_str::<Value>(text) else { return Store::default() };
        let list = |v: Option<&Value>| -> Vec<Mapping> { v.and_then(Value::as_array).map(|a| a.iter().take(MAX_MAPPINGS).filter_map(read_mapping).collect()).unwrap_or_default() };
        Store {
            global: list(v.get("global")),
            projects: v.get("projects").and_then(Value::as_object).map(|o| o.iter().map(|(k, l)| (k.clone(), list(Some(l)))).filter(|(_, l)| !l.is_empty()).collect()).unwrap_or_default(),
        }
    }
    pub fn to_json(&self) -> String {
        json!({ "global": self.global.iter().map(mapping_json).collect::<Vec<_>>(),
                "projects": self.projects.iter().map(|(k, l)| (k.clone(), l.iter().map(mapping_json).collect::<Vec<_>>())).collect::<BTreeMap<_, _>>() })
        .to_string()
    }
    /// A project's mappings and the person's global ones, as the map shows them.
    pub fn for_project(&self, project: &str) -> Vec<Mapping> { self.split_for_project(project).0 }
    /// The same, with the global mappings this project's own control clash with set apart: one control never moves two
    /// things, and in a project the control it was mapped to there wins (the global one still works everywhere else).
    pub fn split_for_project(&self, project: &str) -> (Vec<Mapping>, Vec<Mapping>) {
        let own: Vec<&Mapping> = self.projects.get(project).into_iter().flatten().collect();
        let (hidden, global): (Vec<&Mapping>, Vec<&Mapping>) = self.global.iter().partition(|g| own.iter().any(|o| o.src.clashes(&g.src)));
        (own.into_iter().chain(global).cloned().collect(), hidden.into_iter().cloned().collect())
    }
    /// Takes the map's mappings back: the global ones by their target, the rest under `project`. `shadowed` are the global
    /// ones [`Store::split_for_project`] set apart: they were not on the map and are kept as they are.
    pub fn put(&mut self, project: &str, all: &[Mapping], shadowed: &[Mapping]) {
        self.global = all.iter().filter(|m| is_global(&m.target)).chain(shadowed.iter().filter(|s| !all.iter().any(|m| m.id == s.id || (is_global(&m.target) && m.src.clashes(&s.src))))).cloned().collect();
        let own: Vec<Mapping> = all.iter().filter(|m| !is_global(&m.target)).cloned().collect();
        if own.is_empty() { self.projects.remove(project); } else { self.projects.insert(project.to_string(), own); }
    }
    /// `midi-map.json` in the app's data folder, beside editor-prefs.json (the old `…/Togeda/` copy moves there once).
    pub fn path() -> Option<PathBuf> { Some(crate::prefs::own_file("midi-map.json")) }
    pub fn load() -> Store { Self::path().and_then(|p| std::fs::read_to_string(p).ok()).map(|t| Store::parse(&t)).unwrap_or_default() }
    pub fn save(&self) {
        let Some(p) = Self::path() else { return };
        if let Some(d) = p.parent() { let _ = std::fs::create_dir_all(d); }
        let _ = std::fs::write(p, self.to_json());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct H { vals: HashMap<String, f64>, sets: Vec<(String, f64, bool)>, editor: bool }
    impl Host for H {
        fn kind(&self, k: &str) -> Option<TKind> {
            match k { "vol:a" | "vol:master" | "pan:a" => Some(TKind::Cont), "mute:a" | "loop" => Some(TKind::Toggle), "play" => Some(TKind::Trigger), _ => None }
        }
        fn get(&self, k: &str) -> f64 { self.vals.get(k).copied().unwrap_or(0.0) }
        fn set(&mut self, k: &str, v: f64, c: bool) { self.vals.insert(k.into(), v); self.sets.push((k.into(), v, c)); }
        fn can_edit(&self) -> bool { self.editor }
    }
    fn host() -> H { H { editor: true, ..Default::default() } }
    fn cc(n: u8, v: u8) -> Vec<u8> { vec![0xb0, n, v] }
    fn learned(key: &str, n: u8, h: &mut H) -> MidiMap {
        let mut m = MidiMap::default();
        m.set_on(true);
        m.learn(Some(key), h);
        assert_eq!(m.message("Keys", &cc(n, 10), 0.0, h), Handled::Learned);
        m.set_on(false);
        m
    }

    #[test]
    fn a_mapped_control_says_its_channel_and_message_as_live_does() {
        let s = |kind, ch, n, hi| Src { port: "K".into(), kind, ch, n, hi };
        assert_eq!(on_control(&s(Kind::Cc, 0, 21, false)), "1/CC 21");
        assert_eq!(on_control(&s(Kind::Note, 9, 36, false)), "10/N 36");
        assert_eq!(on_control(&s(Kind::Pb, 0, 0, false)), "1/PB");
        assert_eq!(control_col(&s(Kind::Note, 0, 36, false)), "Note 36");
        assert_eq!(control_col(&s(Kind::Cc, 0, 7, true)), "CC 7 (14-bit)");
        assert_eq!(control_col(&s(Kind::Pb, 0, 0, false)), "Pitch Bend");
    }

    #[test]
    fn decodes_the_messages_controllers_send() {
        assert_eq!(decode(&[0x90, 60, 100]), Some(Msg { kind: Kind::Note, ch: 0, n: 60, v: 100, on: true }));
        assert!(!decode(&[0x90, 60, 0]).unwrap().on, "a note on at 0 is a release");
        assert_eq!(decode(&[0xb2, 7, 64]).map(|m| (m.ch, m.on)), Some((2, true)));
        assert_eq!(decode(&[0xe0, 127, 127]).unwrap().v, 16383);
        assert!(decode(&[0xb0, 7]).is_none() && decode(&[0xf8]).is_none());
        assert_eq!(note_name(60), "C3");
        assert_eq!(src_text(&Src { port: "K".into(), kind: Kind::Cc, ch: 0, n: 21, hi: false }, false), "CC 21 · Ch 1");
        assert_eq!(src_text(&Src { port: "K".into(), kind: Kind::Note, ch: 1, n: 36, hi: true }, false), "Note C1 (14-bit) · Ch 2");
    }

    #[test]
    fn encoders_are_told_from_knobs() {
        assert_eq!(detect_knob(&[1, 1, 1]), Some(KnobMode::Rel2c));
        assert_eq!(detect_knob(&[127, 127, 127]), Some(KnobMode::Rel2c));
        assert_eq!(detect_knob(&[65, 65, 65]), Some(KnobMode::RelBin));
        assert_eq!(detect_knob(&[1, 65, 65, 65]), Some(KnobMode::RelSign));
        assert_eq!(detect_knob(&[10, 20, 30]), None, "a knob with an end");
        assert_eq!(rel_step(KnobMode::Rel2c, 127), -1);
        assert_eq!(rel_step(KnobMode::RelBin, 65), 1);
        assert_eq!(rel_step(KnobMode::RelSign, 66), -2);
    }

    #[test]
    fn learning_maps_one_control_to_one_thing() {
        let mut h = host();
        let mut m = learned("vol:a", 7, &mut h);
        assert_eq!(m.mappings.len(), 1);
        // the same control again for another thing takes it over
        m.set_on(true);
        m.learn(Some("pan:a"), &h);
        m.message("Keys", &cc(7, 5), 0.0, &mut h);
        assert_eq!(m.mappings.len(), 1);
        assert_eq!(m.mappings[0].target, "pan:a");
        // and a thing has one control
        m.learn(Some("pan:a"), &h);
        m.message("Keys", &cc(8, 5), 0.0, &mut h);
        assert_eq!((m.mappings.len(), m.mappings[0].src.n), (1, 8));
        // a target that is gone is not learned
        m.learn(Some("vol:zzz"), &h);
        assert_eq!(m.learning, None);
    }

    #[test]
    fn a_viewer_maps_only_what_every_project_has() {
        let mut h = host();
        h.editor = false;
        let mut m = MidiMap::default();
        m.learn(Some("vol:a"), &h);
        assert_eq!(m.learning, None);
        m.learn(Some("vol:master"), &h);
        assert_eq!(m.learning.as_deref(), Some("vol:master"));
        m.on = true;
        m.message("K", &cc(1, 1), 0.0, &mut h);
        m.on = false;
        h.vals.insert("vol:master".into(), 0.9);
        m.message("K", &cc(1, 127), 1.0, &mut h);
        m.message("K", &cc(1, 127), 2.0, &mut h);
        let mut vh = host();
        vh.editor = false;
        let mut t = MidiMap::new(vec![Mapping { target: "vol:a".into(), ..m.mappings[0].clone() }]);
        t.message("K", &cc(1, 100), 0.0, &mut vh);
        assert!(vh.sets.is_empty(), "a viewer can't move a project's fader");
    }

    #[test]
    fn a_fader_moves_its_target_and_commits_when_let_go() {
        let mut h = host();
        let mut m = learned("vol:a", 7, &mut h);
        h.sets.clear();
        h.vals.insert("vol:a".into(), 0.5);
        // pickup: far from the target, nothing moves until the fader crosses it
        m.message("Keys", &cc(7, 20), 0.0, &mut h);
        m.message("Keys", &cc(7, 40), 1.0, &mut h);
        assert!(h.sets.is_empty(), "not crossed yet");
        m.message("Keys", &cc(7, 70), 2.0, &mut h);
        assert_eq!(h.sets.len(), 1);
        assert!(!h.sets[0].2, "moving, not committed");
        m.message("Keys", &cc(7, 90), 3.0, &mut h);
        assert!(m.settling());
        m.tick(100.0, &mut h);
        assert_eq!(h.sets.len(), 2, "still moving");
        m.tick(500.0, &mut h);
        let last = h.sets.last().unwrap();
        assert!(last.2 && (last.1 - 90.0 / 127.0).abs() < 1e-9, "committed once, at the last value");
        assert!(!m.settling());
    }

    #[test]
    fn takeover_none_jumps_and_scale_meets_at_the_end() {
        let mut h = host();
        let mut m = learned("vol:a", 7, &mut h);
        m.mappings[0].takeover = Takeover::None;
        m.message("Keys", &cc(7, 127), 0.0, &mut h);
        assert_eq!(h.get("vol:a"), 1.0);
        let mut h = host();
        let mut m = learned("vol:a", 7, &mut h);
        m.mappings[0].takeover = Takeover::Scale;
        h.vals.insert("vol:a".into(), 0.8);
        m.message("Keys", &cc(7, 20), 0.0, &mut h);
        m.message("Keys", &cc(7, 10), 1.0, &mut h);
        let down = h.get("vol:a");
        assert!(down < 0.8 && down > 0.0, "scales toward the knob: {down}");
        m.message("Keys", &cc(7, 0), 2.0, &mut h);
        assert!(h.get("vol:a") < down);
    }

    #[test]
    fn min_and_max_cover_part_of_the_travel_even_backwards() {
        let mut h = host();
        let mut m = learned("vol:a", 7, &mut h);
        m.mappings[0].takeover = Takeover::None;
        m.update(&m.mappings[0].id.clone(), |x| { x.min = 1.0; x.max = 0.5; });
        m.message("Keys", &cc(7, 0), 0.0, &mut h);
        assert_eq!(h.get("vol:a"), 1.0);
        m.message("Keys", &cc(7, 127), 1.0, &mut h);
        assert_eq!(h.get("vol:a"), 0.5);
    }

    #[test]
    fn buttons_press_toggles_and_triggers_once() {
        let mut h = host();
        let mut m = learned("play", 20, &mut h);
        h.sets.clear();
        m.message("Keys", &cc(20, 127), 0.0, &mut h);
        m.message("Keys", &cc(20, 127), 1.0, &mut h);
        assert_eq!(h.sets.len(), 1, "held is one press");
        m.message("Keys", &cc(20, 0), 2.0, &mut h);
        m.message("Keys", &cc(20, 127), 3.0, &mut h);
        assert_eq!(h.sets.len(), 2);
        assert_eq!(m.message("Keys", &[0x90, 60, 100], 4.0, &mut h), Handled::Played, "an unmapped note is for playing");
    }

    #[test]
    fn an_encoder_steps_from_where_the_target_is() {
        let mut h = host();
        let mut m = learned("vol:a", 7, &mut h);
        h.vals.insert("vol:a".into(), 0.5);
        for i in 0..4 { m.message("Keys", &cc(7, 1), i as f64, &mut h); }
        assert_eq!(m.mappings[0].knob, KnobMode::Rel2c, "found by itself");
        assert!(h.get("vol:a") > 0.5 && h.get("vol:a") < 0.6);
        m.message("Keys", &cc(7, 127), 9.0, &mut h);
        assert!(h.get("vol:a") < 0.55);
    }

    #[test]
    fn a_14_bit_fader_joins_its_two_bytes() {
        let mut h = host();
        let mut m = learned("vol:a", 3, &mut h);
        m.mappings[0].takeover = Takeover::None;
        m.set_on(true);
        m.learn(Some("vol:a"), &h);
        m.message("Keys", &cc(35, 0), 0.0, &mut h);
        assert!(m.mappings[0].src.hi, "CC n+32 right after CC n makes it 14-bit");
        m.set_on(false);
        m.message("Keys", &cc(3, 127), 1.0, &mut h);
        m.message("Keys", &cc(35, 127), 2.0, &mut h);
        assert!((h.get("vol:a") - 1.0).abs() < 1e-9);
        assert_eq!(m.message("Keys", &cc(35, 0), 3.0, &mut h), Handled::Mapped, "the bottom byte is not for playing");
    }

    #[test]
    fn saved_mappings_round_trip_per_project_and_bad_ones_drop() {
        let mut h = host();
        let m = learned("vol:a", 7, &mut h);
        let mut m2 = learned("play", 9, &mut h);
        m2.mappings.extend(m.mappings.clone());
        let mut s = Store::default();
        s.put("p1", &m2.mappings, &[]);
        assert_eq!(s.global.len(), 1);
        assert_eq!(s.projects["p1"].len(), 1);
        let again = Store::parse(&s.to_json());
        assert_eq!(again, s);
        assert_eq!(again.for_project("p1").len(), 2);
        assert_eq!(again.for_project("other").len(), 1, "another project has only the global ones");
        assert_eq!(Store::parse("junk"), Store::default());
        let bad = r#"{"global":[{"id":"x","src":{"port":"K","kind":"cc","ch":99,"n":1},"target":"play","min":0,"max":1,"takeover":"none","knob":"auto"}]}"#;
        assert!(Store::parse(bad).global.is_empty(), "channel out of range");
        let mut s2 = s.clone();
        s2.put("p1", &[], &[]);
        assert!(s2.projects.is_empty() && s2.global.is_empty());
    }

    #[test]
    fn a_pending_move_is_committed_even_if_its_mapping_is_edited_or_deleted_first() {
        for edit in 0..3 {
            let mut h = host();
            let mut m = learned("vol:a", 7, &mut h);
            m.mappings[0].takeover = Takeover::None;
            let id = m.mappings[0].id.clone();
            m.message("Keys", &cc(7, 90), 0.0, &mut h);
            assert!(h.sets.last().is_some_and(|s| !s.2), "moving, not committed");
            match edit {
                0 => { m.update(&id, |x| x.max = 0.5); }
                1 => { m.remove(&id); }
                _ => { m.set_on(true); m.learn(Some("vol:a"), &h); m.message("Keys", &cc(8, 1), 10.0, &mut h); } // learned onto another control: replaced
            }
            assert!(m.settling(), "the move waits for its commit");
            m.tick(100.0, &mut h);
            assert!(h.sets.last().is_some_and(|s| !s.2) || edit == 2, "not yet");
            m.tick(1000.0, &mut h);
            assert!(!m.settling());
            assert!(h.sets.iter().any(|s| s.0 == "vol:a" && s.2 && (s.1 - 90.0 / 127.0).abs() < 1e-9), "edit {edit}: the value reached the project: {:?}", h.sets);
        }
    }

    /// A host where `sel:vol` is whichever track is selected, and a move keeps the track it began on until it is committed.
    #[derive(Default)]
    struct SelH { sel: &'static str, moving: Option<&'static str>, vals: HashMap<&'static str, f64> }
    impl Host for SelH {
        fn kind(&self, k: &str) -> Option<TKind> { (k == "sel:vol").then_some(TKind::Cont) }
        fn get(&self, _: &str) -> f64 { self.vals[self.moving.unwrap_or(self.sel)] }
        fn set(&mut self, _: &str, v: f64, c: bool) { let t = *self.moving.get_or_insert(self.sel); self.vals.insert(t, v); if c { self.moving = None; } }
        fn can_edit(&self) -> bool { true }
    }

    #[test]
    fn selecting_another_track_before_a_commit_does_not_make_it_jump() {
        let mut h = SelH { sel: "A", vals: HashMap::from([("A", 0.5), ("B", 1.0)]), ..Default::default() };
        let mut m = MidiMap::default();
        m.set_on(true);
        m.learn(Some("sel:vol"), &h);
        m.message("Keys", &cc(7, 10), 0.0, &mut h);
        m.set_on(false);
        m.message("Keys", &cc(7, 64), 1.0, &mut h); // A follows the fader (Pickup, already where the knob is)
        assert!((h.vals["A"] - 64.0 / 127.0).abs() < 1e-9);
        h.sel = "B"; // the person selects B before the commit
        m.tick(1000.0, &mut h);
        assert_eq!(h.moving, None);
        m.message("Keys", &cc(7, 65), 1001.0, &mut h);
        assert_eq!(h.vals["B"], 1.0, "B waits for the knob to cross it (Pickup)");
    }

    #[test]
    fn a_control_mapped_in_a_project_beats_the_global_one_there_only() {
        let mut h = host();
        let fader = learned("vol:a", 7, &mut h).mappings; // CC 7 moves a project's fader
        let mut play = learned("play", 7, &mut h).mappings; // and in another project CC 7 is Play (global)
        play[0].id = "play-id".into(); // (two fresh maps hand out the same first id)
        let mut s = Store::default();
        s.put("A", &fader, &[]);
        s.put("B", &play, &[]);
        let (shown, shadowed) = s.split_for_project("A");
        assert_eq!((shown.len(), shadowed.len()), (1, 1), "CC 7 moves the fader in A, and Play is set apart");
        assert_eq!(shown[0].target, "vol:a");
        assert_eq!(s.for_project("B").len(), 1, "B has only the global one");
        // Saving from A keeps the shadowed global mapping
        s.put("A", &shown, &shadowed);
        assert_eq!(s.global.len(), 1);
        assert_eq!(s.global[0].target, "play");
        // A 14-bit fader clashes with its second byte too
        let mut hi = fader[0].clone();
        hi.src.hi = true;
        let mut other = play[0].clone();
        other.src.n = 39;
        assert!(hi.src.clashes(&other.src));
    }
}
