//! A controller surface (Leo 2026-12-02, picks 1 and 4 of the controller scripts page): one controller, read from its
//! file ([`super::file`]), with two layouts.
//!
//! - **Device**: the selected plug-in on the knobs and its switches on the keys ([`super::maps`]). A turn moves the
//!   setting at once (heard, Touch and Latch record it) and is one Undo step once the knob rests or is let go. A key
//!   flips an on/off or steps through a choice; key 16 is the plug-in's on/off. Left and right go to the plug-in
//!   before or after on the track.
//! - **Steps**: the selected MIDI clip's bar, 16 steps of a 16th on the 16 keys, as Push's step sequencer and the o11's
//!   clip steps in Live. A key turns its step on (a note at the last pitch used) or off on its release; its knob moves
//!   the step's notes a semitone a step, with Ctrl held their velocity, with Alt their length in sixths of a step;
//!   Shift+Alt+key makes the step the loop's last; Tab+key shreds it (a random note near the last pitch), Tab+Shift
//!   every step that's on in the bar. Left and right go a bar back or on. The notes are the clip's, so the piano roll
//!   shows every change and each one is a named Undo step.
//!
//! Nothing here draws or talks to the app: messages and the project as it is come in, what to do and what to light go
//! out ([`Act`], [`Surface::lights`]). The window applies the acts the same way its own controls do.
use super::file::{Controller, Mod, Palette};
use super::maps::{SlotMap, DEVICE_ON};
use crate::midimap::{decode, note_name, rel_step, KnobMode, Kind};
use project::edit::notes::NotePut;
use project::types::Note;
use std::collections::BTreeSet;

/// A 16th note in source ticks (960 a beat).
pub const STEP: f64 = 240.0;
/// Steps a page: a bar of 4/4.
pub const PAGE: usize = 16;
/// A turn is one Undo step once its knob rests this long (unless a finger is still on it).
pub const REST_MS: f64 = 400.0;
/// A knob's fine steps: one detent is this share of a setting's travel.
const DETENT: f64 = 1.0 / 128.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layout { Device, Steps }

/// The plug-in on the knobs.
pub struct DeviceCtx<'a> {
    pub track: &'a str,
    pub slot: &'a str,
    pub name: &'a str,
    /// Not bypassed.
    pub on: bool,
    pub params: &'a [applink::msg::Param],
    pub map: &'a SlotMap,
}

/// The MIDI clip on the keys: its notes, and the part the steps cover, in source ticks.
pub struct ClipCtx<'a> {
    pub id: &'a str,
    pub notes: &'a [Note],
    pub start: f64,
    pub len: f64,
    /// Where it plays now, in the same ticks.
    pub playhead: Option<f64>,
}

#[derive(Default)]
pub struct Ctx<'a> {
    pub device: Option<DeviceCtx<'a>>,
    pub clip: Option<ClipCtx<'a>>,
}

/// What a controller asks the window to do.
#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    /// Move a plug-in's setting (`id` [`DEVICE_ON`]: its on/off, 1 on). Live until `commit`, then one Undo step.
    Param { track: String, slot: String, id: String, v: f64, commit: bool },
    /// Edit the clip's notes, as one Undo step named `what`.
    Notes { clip: String, put: Vec<NotePut>, remove: Vec<String>, what: String },
    /// Set the clip's loop to `len` ticks from `start`.
    Loop { clip: String, start: f64, len: f64 },
    /// Pick the plug-in before (-1) or after (1) on the track.
    Pick(i32),
    /// A knob touched or let go.
    Touch { knob: usize, on: bool },
    /// Words for the info bar.
    Status(String),
    Layout(Layout),
}

/// A knob turning a setting: what it moved and when, until it's let go or rests.
#[derive(Clone, Debug)]
struct Run { track: String, slot: String, id: String, origin: f64, raw: f64, steps: i64, at: f64 }

impl Run {
    /// Where the setting is: a setting in steps moves a whole step once the turn has gone that far from where it began.
    fn value(&self) -> f64 {
        if self.steps <= 0 { return self.raw; }
        let n = self.steps as f64;
        (self.origin + ((self.raw - self.origin) * n + 1e-9 * (self.raw - self.origin).signum()).trunc() / n).clamp(0.0, 1.0)
    }
}

/// A knob moving a step's notes: drawn as they will be, written when it rests.
#[derive(Clone, Debug)]
struct StepRun { clip: String, knob: usize, remove: Vec<String>, notes: Vec<(f64, f64, f64, f64)>, what: &'static str, at: f64 }

pub struct Surface {
    pub def: Controller,
    pub port: String,
    pub layout: Layout,
    /// The bar the steps show, from the clip's start.
    pub bar: usize,
    /// The pitch a new step gets: the last one used.
    pub pitch: f64,
    held: BTreeSet<Mod>,
    touched: Vec<bool>,
    runs: Vec<Option<Run>>,
    step_run: Option<StepRun>,
    /// Steps keys held: whether their knob turned meanwhile (then the release doesn't turn the step off).
    pressed: Vec<Option<bool>>,
    /// The colour each key was last sent (None: not yet).
    lit: Vec<Option<u8>>,
    seed: u64,
}

// The o11's palette (its firmware's docs/leds.md).
pub const OFF: u8 = 0;
pub const DIM: u8 = 1;
pub const HALF_WHITE: u8 = 2;
pub const WHITE: u8 = 3;
pub const GREEN: u8 = 53;
const GREEN_DARK: u8 = 54;
const GREEN_DARKER: u8 = 55;
/// A choice's colours, by its value (red, yellow, green, blue, purple, white), as the o11's Live script lights them.
const CHOICES: [u8; 6] = [5, 21, 53, 77, 105, 3];

impl Surface {
    pub fn new(def: Controller, port: &str) -> Surface {
        let (k, n) = (def.knobs.len(), def.keys.len());
        Surface { def, port: port.to_string(), layout: Layout::Device, bar: 0, pitch: 60.0, held: BTreeSet::new(), touched: vec![false; k], runs: vec![None; k], step_run: None, pressed: vec![None; n], lit: vec![None; n], seed: 0x9e37_79b9_7f4a_7c15 }
    }

    /// Every light is sent again with the next [`Surface::lights`] (the controller came back, another window lit it).
    pub fn relight(&mut self) { self.lit.iter_mut().for_each(|l| *l = None); }

    pub fn set_layout(&mut self, l: Layout, ctx: &Ctx) -> Vec<Act> {
        if l == self.layout { return vec![]; }
        let mut out = self.settle(ctx);
        self.layout = l;
        self.pressed.iter_mut().for_each(|p| *p = None);
        out.push(Act::Layout(l));
        out.push(Act::Status(match l { Layout::Steps => "Steps on the keys".into(), Layout::Device => "Plug-in on the knobs".into() }));
        out
    }

    /// Whether a knob is waiting for its Undo step.
    pub fn settling(&self) -> bool { self.runs.iter().any(Option::is_some) || self.step_run.is_some() }

    /// A message from the controller's port.
    pub fn message(&mut self, d: &[u8], now: f64, ctx: &Ctx) -> Vec<Act> {
        let Some(m) = decode(d) else { return vec![] };
        if m.ch != self.def.ch || m.kind == Kind::Pb { return vec![]; }
        let n = m.n;
        if m.kind == Kind::Note {
            let Some(k) = self.def.keys.iter().position(|x| *x == n) else { return vec![] };
            return if m.on { self.key_down(k, now, ctx) } else { self.key_up(k, ctx) };
        }
        let v = m.v as i32;
        if self.def.steps_cc == Some(n) { return self.set_layout(if m.on { Layout::Steps } else { Layout::Device }, ctx); }
        if let Some((md, _)) = self.def.held.iter().find(|(_, c)| **c == n) {
            if m.on { self.held.insert(*md); } else { self.held.remove(md); }
            return vec![];
        }
        if (self.def.page_left == Some(n) || self.def.page_right == Some(n)) && m.on {
            let d = if self.def.page_right == Some(n) { 1 } else { -1 };
            return self.page(d, ctx);
        }
        if let Some(k) = self.def.touches.iter().position(|x| *x == n) {
            if k >= self.touched.len() { return vec![]; }
            self.touched[k] = m.on;
            let mut out = vec![Act::Touch { knob: k, on: m.on }];
            if m.on { out.extend(self.say_knob(k, ctx)); } else { out.extend(self.commit_knob(k, ctx)); }
            return out;
        }
        if let Some(k) = self.def.knobs.iter().position(|x| *x == n) {
            return self.turn(k, v, now, ctx);
        }
        vec![]
    }

    /// Every frame: turns that rested become their Undo step.
    pub fn tick(&mut self, now: f64, ctx: &Ctx) -> Vec<Act> {
        let mut out = vec![];
        for k in 0..self.runs.len() {
            if self.runs[k].as_ref().is_some_and(|r| now - r.at >= REST_MS) && !self.touched[k] { out.extend(self.commit_knob(k, ctx)); }
        }
        if let Some(r) = &self.step_run && now - r.at >= REST_MS && !self.touched.get(r.knob).copied().unwrap_or(false) { out.extend(self.commit_steps()); }
        out
    }

    /// Everything waiting is written now (the layout changes, the window closes).
    pub fn settle(&mut self, ctx: &Ctx) -> Vec<Act> {
        let mut out = vec![];
        for k in 0..self.runs.len() { out.extend(self.commit_knob(k, ctx)); }
        out.extend(self.commit_steps());
        out
    }

    fn page(&mut self, d: i32, ctx: &Ctx) -> Vec<Act> {
        match self.layout {
            Layout::Device => vec![Act::Pick(d)],
            Layout::Steps => {
                let Some(c) = &ctx.clip else { return vec![] };
                let bars = bars(c.len);
                let out = self.commit_steps();
                self.bar = (self.bar as i64 + d as i64).clamp(0, bars as i64 - 1) as usize;
                let mut out = out;
                out.push(Act::Status(format!("Bar {} of {bars}", self.bar + 1)));
                out
            }
        }
    }

    // ---------- the device ----------

    fn param<'a>(ctx: &'a Ctx, id: &str) -> Option<&'a applink::msg::Param> { ctx.device.as_ref()?.params.iter().find(|p| p.id == id) }

    fn turn(&mut self, k: usize, v: i32, now: f64, ctx: &Ctx) -> Vec<Act> {
        let rel = self.def.knob_mode != KnobMode::Abs;
        let step = if rel { rel_step(self.def.knob_mode, v) } else { 0 };
        if self.layout == Layout::Steps { return if rel { self.turn_step(k, step, now, ctx) } else { vec![] }; }
        let Some(dev) = &ctx.device else { return vec![] };
        let Some(id) = dev.map.knobs.get(k).cloned().flatten() else { return vec![] };
        if id == DEVICE_ON { return vec![]; }
        let Some(p) = Self::param(ctx, &id) else { return vec![] };
        let same = self.runs[k].as_ref().is_some_and(|r| r.id == id && r.slot == dev.slot && r.track == dev.track);
        let (origin, cur) = match &self.runs[k] { Some(r) if same => (r.origin, r.raw), _ => (snap(p.v, p.steps), p.v) };
        let raw = if rel {
            let fine = if self.held.contains(&Mod::Shift) { 0.125 } else { 1.0 };
            // A setting in steps moves a step every two detents.
            let per = if p.steps > 0 { 0.5 / p.steps as f64 } else { DETENT * fine };
            (cur + step as f64 * per).clamp(0.0, 1.0)
        } else { v as f64 / 127.0 };
        let run = Run { track: dev.track.into(), slot: dev.slot.into(), id: id.clone(), origin, raw, steps: p.steps, at: now };
        let out_v = run.value();
        self.runs[k] = Some(run);
        vec![Act::Param { track: dev.track.into(), slot: dev.slot.into(), id, v: out_v, commit: false }, Act::Status(format!("{}: {}", p.name, pct(out_v, p.steps)))]
    }

    fn commit_knob(&mut self, k: usize, _ctx: &Ctx) -> Vec<Act> {
        let Some(r) = self.runs.get_mut(k).and_then(Option::take) else {
            if self.step_run.as_ref().is_some_and(|r| r.knob == k) { return self.commit_steps(); }
            return vec![];
        };
        let v = r.value();
        vec![Act::Param { track: r.track, slot: r.slot, id: r.id, v, commit: true }]
    }

    fn say_knob(&self, k: usize, ctx: &Ctx) -> Vec<Act> {
        match self.layout {
            Layout::Device => {
                let Some(id) = ctx.device.as_ref().and_then(|d| d.map.knobs.get(k).cloned().flatten()) else { return vec![Act::Status(format!("Knob {}: nothing on it", k + 1))] };
                let Some(p) = Self::param(ctx, &id) else { return vec![] };
                vec![Act::Status(format!("{}: {}", p.name, if p.text.is_empty() { pct(p.v, p.steps) } else { p.text.clone() }))]
            }
            Layout::Steps => self.say_step(k, ctx),
        }
    }

    fn key_down(&mut self, k: usize, now: f64, ctx: &Ctx) -> Vec<Act> {
        if self.layout == Layout::Steps { return self.step_down(k, now, ctx); }
        let Some(dev) = &ctx.device else { return vec![] };
        let Some(id) = dev.map.keys.get(k).cloned().flatten() else { return vec![] };
        let (track, slot) = (dev.track.to_string(), dev.slot.to_string());
        if id == DEVICE_ON {
            let on = !dev.on;
            return vec![Act::Param { track, slot, id, v: if on { 1.0 } else { 0.0 }, commit: true }, Act::Status(format!("{} {}", dev.name, if on { "On" } else { "Off" }))];
        }
        let Some(p) = Self::param(ctx, &id) else { return vec![] };
        let v = next_value(p.v, p.steps);
        vec![Act::Param { track, slot, id, v, commit: true }, Act::Status(format!("{}: {}", p.name, pct(v, p.steps)))]
    }

    fn key_up(&mut self, k: usize, ctx: &Ctx) -> Vec<Act> {
        if self.layout != Layout::Steps { return vec![]; }
        let Some(turned) = self.pressed.get_mut(k).and_then(Option::take) else { return vec![] };
        if turned { return vec![]; }
        self.toggle_step(k, ctx)
    }

    // ---------- the steps ----------

    fn t0(&self, c: &ClipCtx, k: usize) -> Option<f64> {
        let i = self.bar * PAGE + k;
        let t = i as f64 * STEP;
        (k < PAGE && t < c.len - 1e-6).then_some(c.start + t)
    }

    /// The notes starting in key `k`'s step, as they are (or as a knob is moving them).
    fn step_notes(&self, c: &ClipCtx, k: usize) -> Vec<(f64, f64, f64, f64)> {
        if let Some(r) = &self.step_run && r.knob == k && r.clip == c.id { return r.notes.clone(); }
        let Some(t0) = self.t0(c, k) else { return vec![] };
        c.notes.iter().filter(|n| !n.off && n.t >= t0 - 1e-6 && n.t < t0 + STEP - 1e-6).map(|n| (n.p as f64, n.t, n.d, n.v as f64)).collect()
    }
    fn step_ids(&self, c: &ClipCtx, k: usize) -> Vec<String> {
        let Some(t0) = self.t0(c, k) else { return vec![] };
        c.notes.iter().filter(|n| !n.off && n.t >= t0 - 1e-6 && n.t < t0 + STEP - 1e-6).map(|n| n.id.clone()).collect()
    }

    fn step_down(&mut self, k: usize, _now: f64, ctx: &Ctx) -> Vec<Act> {
        let Some(c) = &ctx.clip else { return vec![Act::Status("Select a MIDI clip for steps".into())] };
        let end = self.held.contains(&Mod::Shift) && self.held.contains(&Mod::Alt);
        if end {
            let len = ((self.bar * PAGE + k + 1) as f64) * STEP;
            return vec![Act::Loop { clip: c.id.into(), start: c.start, len }, Act::Status(format!("Loop ends after step {}", self.bar * PAGE + k + 1))];
        }
        if self.held.contains(&Mod::Tab) {
            let mut out = self.commit_steps();
            let ks: Vec<usize> = if self.held.contains(&Mod::Shift) { (0..PAGE).filter(|&j| !self.step_notes(c, j).is_empty()).collect() } else { vec![k] };
            let (mut put, mut remove) = (vec![], vec![]);
            for j in ks {
                let Some(t0) = self.t0(c, j) else { continue };
                remove.extend(self.step_ids(c, j));
                let p = (self.pitch + (self.rand() % 15) as f64 - 7.0).clamp(0.0, 127.0);
                let v = 60.0 + (self.rand() % 68) as f64;
                put.push(NotePut { p, t: t0, d: STEP, v, c: None, r: None, op: None });
            }
            if !put.is_empty() { out.push(Act::Notes { clip: c.id.into(), put, remove, what: "Shred Steps".into() }); }
            return out;
        }
        if self.t0(c, k).is_none() { return vec![]; }
        if let Some(p) = self.pressed.get_mut(k) { *p = Some(false); }
        self.say_step(k, ctx)
    }

    fn toggle_step(&mut self, k: usize, ctx: &Ctx) -> Vec<Act> {
        let Some(c) = &ctx.clip else { return vec![] };
        let Some(t0) = self.t0(c, k) else { return vec![] };
        let mut out = self.commit_steps();
        let ids = self.step_ids(c, k);
        let n = self.bar * PAGE + k + 1;
        if ids.is_empty() {
            out.push(Act::Notes { clip: c.id.into(), put: vec![NotePut { p: self.pitch, t: t0, d: STEP, v: 100.0, c: None, r: None, op: None }], remove: vec![], what: format!("Step {n} On") });
        } else {
            out.push(Act::Notes { clip: c.id.into(), put: vec![], remove: ids, what: format!("Step {n} Off") });
        }
        out
    }

    fn turn_step(&mut self, k: usize, step: i32, now: f64, ctx: &Ctx) -> Vec<Act> {
        let Some(c) = &ctx.clip else { return vec![] };
        if step == 0 || self.t0(c, k).is_none() { return vec![]; }
        if let Some(Some(t)) = self.pressed.get_mut(k) { *t = true; }
        let what = if self.held.contains(&Mod::Ctrl) { "Step Velocity" } else if self.held.contains(&Mod::Alt) { "Step Length" } else { "Transpose Step" };
        let mut out = vec![];
        if self.step_run.as_ref().is_some_and(|r| r.knob != k || r.clip != c.id || r.what != what) { out.extend(self.commit_steps()); }
        let notes = self.step_notes(c, k);
        if notes.is_empty() {
            if what == "Transpose Step" {
                self.pitch = (self.pitch + step as f64).clamp(0.0, 127.0);
                out.push(Act::Status(format!("New steps: {}", note_name(self.pitch as u8))));
            }
            return out;
        }
        let remove = match &self.step_run { Some(r) if r.knob == k => r.remove.clone(), _ => self.step_ids(c, k) };
        let s = step as f64;
        let notes: Vec<(f64, f64, f64, f64)> = notes.into_iter().map(|(p, t, d, v)| match what {
            "Step Velocity" => (p, t, d, (v + 2.0 * s).clamp(1.0, 127.0)),
            "Step Length" => (p, t, (d + s * STEP / 6.0).clamp(STEP / 6.0, STEP * PAGE as f64 * 4.0), v),
            _ => ((p + s).clamp(0.0, 127.0), t, d, v),
        }).collect();
        if what == "Transpose Step" && let Some(n) = notes.first() { self.pitch = n.0; }
        self.step_run = Some(StepRun { clip: c.id.into(), knob: k, remove, notes, what, at: now });
        out.extend(self.say_step(k, ctx));
        out
    }

    fn commit_steps(&mut self) -> Vec<Act> {
        let Some(r) = self.step_run.take() else { return vec![] };
        let put = r.notes.iter().map(|&(p, t, d, v)| NotePut { p, t, d, v, c: None, r: None, op: None }).collect();
        vec![Act::Notes { clip: r.clip, put, remove: r.remove, what: r.what.into() }]
    }

    fn say_step(&self, k: usize, ctx: &Ctx) -> Vec<Act> {
        let Some(c) = &ctx.clip else { return vec![] };
        if self.t0(c, k).is_none() { return vec![]; }
        let n = self.bar * PAGE + k + 1;
        let notes = self.step_notes(c, k);
        let text = if notes.is_empty() { format!("Step {n}: off, a press puts {}", note_name(self.pitch as u8)) } else {
            let names: Vec<String> = notes.iter().map(|x| note_name(x.0 as u8)).collect();
            let v = notes.iter().map(|x| x.3).fold(0.0, f64::max);
            let d = notes.iter().map(|x| x.2).fold(0.0, f64::max);
            format!("Step {n}: {} · velocity {} · {} sixths", names.join(" "), v.round(), (d / (STEP / 6.0)).round())
        };
        vec![Act::Status(text)]
    }

    fn rand(&mut self) -> u64 { self.seed ^= self.seed << 13; self.seed ^= self.seed >> 7; self.seed ^= self.seed << 17; self.seed }

    // ---------- lights ----------

    /// Each key's colour now, in the o11's palette.
    pub fn colours(&self, ctx: &Ctx) -> Vec<u8> {
        let n = self.def.keys.len();
        match self.layout {
            Layout::Device => {
                let Some(dev) = &ctx.device else { return vec![OFF; n] };
                (0..n).map(|k| match dev.map.keys.get(k).cloned().flatten() {
                    None => OFF,
                    Some(id) if id == DEVICE_ON => if dev.on { GREEN } else { HALF_WHITE },
                    Some(id) => match Self::param(ctx, &id) {
                        None => OFF,
                        Some(p) if p.steps <= 1 => if p.v >= 0.5 { GREEN } else { HALF_WHITE },
                        Some(p) => CHOICES[((p.v * p.steps as f64).round() as usize) % CHOICES.len()],
                    },
                }).collect()
            }
            Layout::Steps => {
                let Some(c) = &ctx.clip else { return vec![OFF; n] };
                let play = c.playhead.and_then(|t| { let i = ((t - c.start) / STEP).floor(); (i >= 0.0).then(|| i as usize) });
                (0..n).map(|k| {
                    if self.t0(c, k).is_none() { return OFF; }
                    if play == Some(self.bar * PAGE + k) { return WHITE; }
                    let notes = self.step_notes(c, k);
                    if notes.is_empty() { return DIM; }
                    if self.held.contains(&Mod::Ctrl) {
                        let v = notes.iter().map(|x| x.3).fold(0.0, f64::max);
                        return if v >= 100.0 { GREEN } else if v >= 60.0 { GREEN_DARK } else { GREEN_DARKER };
                    }
                    if self.held.contains(&Mod::Alt) {
                        let d = notes.iter().map(|x| x.2).fold(0.0, f64::max);
                        return if d >= STEP { GREEN } else if d >= STEP / 2.0 { GREEN_DARK } else { GREEN_DARKER };
                    }
                    GREEN
                }).collect()
            }
        }
    }

    /// The MIDI that brings the keys' lights to [`Surface::colours`]: only the keys that changed.
    pub fn lights(&mut self, ctx: &Ctx) -> Vec<Vec<u8>> {
        if !self.def.key_light { return vec![]; }
        let cs = self.colours(ctx);
        let mut out = vec![];
        for (k, c) in cs.into_iter().enumerate() {
            let c = match self.def.palette { Palette::O11 => c, Palette::OnOff => if c == OFF || c == DIM || c == HALF_WHITE { 0 } else { 127 } };
            if self.lit[k] == Some(c) { continue; }
            self.lit[k] = Some(c);
            out.push(vec![0x90 | self.def.ch, self.def.keys[k], c]);
        }
        out
    }

    /// Everything dark (the window lets go of the controller).
    pub fn dark(&mut self) -> Vec<Vec<u8>> {
        if !self.def.key_light { return vec![]; }
        self.lit.iter_mut().for_each(|l| *l = Some(OFF));
        self.def.keys.iter().map(|n| vec![0x90 | self.def.ch, *n, 0]).collect()
    }

    /// Whether a knob is touched now, and the held keys (for a companion app's picture of the controller).
    pub fn touched(&self, k: usize) -> bool { self.touched.get(k).copied().unwrap_or(false) }
    pub fn holding(&self, m: Mod) -> bool { self.held.contains(&m) }
}

/// How many bars of 16 steps a length has (at least one).
pub fn bars(len: f64) -> usize { ((len / (STEP * PAGE as f64)) - 1e-9).ceil().max(1.0) as usize }

/// A setting in steps sits on one.
fn snap(v: f64, steps: i64) -> f64 { if steps > 0 { (v * steps as f64).round() / steps as f64 } else { v } }

/// A key's press: an on/off flips, a choice goes to the next value (from the last back to the first).
pub fn next_value(v: f64, steps: i64) -> f64 {
    if steps <= 1 { return if v >= 0.5 { 0.0 } else { 1.0 }; }
    let i = (v * steps as f64).round() as i64;
    (if i >= steps { 0 } else { i + 1 }) as f64 / steps as f64
}

fn pct(v: f64, steps: i64) -> String { if steps > 0 { format!("{} of {}", (v * steps as f64).round() as i64 + 1, steps + 1) } else { format!("{}%", (v * 100.0).round()) } }

#[cfg(test)]
mod tests;
