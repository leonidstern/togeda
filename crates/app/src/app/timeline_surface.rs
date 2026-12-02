//! Controller surfaces in the window (Leo 2026-12-02, "ok do 1-5"; editor_core surface/): a controller with a file
//! (the o11 built in, others in ~/Music/Togeda/Controllers) gets its own layout: the selected plug-in on its knobs
//! and keys (AutoMap, or the person's map for that plug-in), or the selected MIDI clip's steps on its keys. Its
//! messages never play or record; MIDI Map mode still learns from it. What it does goes through the same paths as the
//! mouse (a plug-in's knob, the piano roll's notes), so Touch and Latch record it and Undo names each step. The o11
//! app hears what it shows over its link (surface/link.rs), and a map made there comes back as the person's.
use super::Timeline;
use editor_core::surface::core::{Act, ClipCtx, Ctx, DeviceCtx, Layout, Surface};
use editor_core::surface::file::{self, Controller};
use editor_core::surface::link::{self, Event, FromApp, Link};
use editor_core::surface::maps::{Maps, SlotMap, DEVICE_ON};
use gpui::{Context, Window};
use std::collections::BTreeSet;

/// How often the Controllers folder is looked at for new or changed files.
const SCAN_MS: f64 = 2000.0;

#[derive(Default)]
pub struct SurfaceUi {
    defs: Vec<Controller>,
    /// Files that couldn't be read, with why (said once in the info bar).
    problems: Vec<(String, String)>,
    stamp: Vec<(String, u64, u128)>,
    scanned: f64,
    surfaces: Vec<Surface>,
    ports_sent: Option<Vec<String>>,
    maps: Option<Maps>,
    asked: BTreeSet<(String, String)>,
    link: Option<Link>,
    dev_id: u64,
    sent_device: Option<String>,
    sent_values: Vec<(usize, f64)>,
    sent_steps: Option<String>,
    /// The o11 app says the o11 runs another device: its surface rests (dark).
    resting: bool,
    /// The plug-in on the knobs (track, slot, plug-in id), for the app's maps.
    shown: Option<(String, String, String)>,
}

impl SurfaceUi {
    /// Whether messages from `port` are a surface's.
    pub fn takes(&self, port: &str) -> bool { self.surfaces.iter().any(|s| s.port == port) }
}

/// The project as a surface needs it this frame, owned so [`Ctx`] can borrow it.
struct Here {
    dev: Option<(String, String, String, String, bool, bool)>, // track, slot, name, plug-in id, on, instrument
    params: Vec<applink::msg::Param>,
    map: SlotMap,
    clip: Option<(String, String, Vec<project::types::Note>, f64, f64, Option<f64>)>, // id, name, notes, start, len, playhead
    track_name: Option<String>,
}

impl Timeline {
    /// The surfaces' frame: controllers found, their messages (`msgs`, already kept from MIDI Map), what rested, lights,
    /// and the o11 app's link.
    pub(super) fn surface_frame(&mut self, msgs: Vec<(String, Vec<u8>)>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(l) = self.live() else { return };
        let now = editor_core::midi::now_ms();
        self.surface_scan(now, &l);
        if self.surface.link.is_none() { self.surface.link = Some(Link::start(env!("CARGO_PKG_VERSION"))); }
        let here = self.surface_here(cx);
        let ctx = here_ctx(&here);
        let mut acts = vec![];
        for (port, d) in msgs {
            if self.surface.resting { continue; }
            if let Some(s) = self.surface.surfaces.iter_mut().find(|s| s.port == port) { acts.extend(s.message(&d, now, &ctx)); }
        }
        for s in &mut self.surface.surfaces { acts.extend(s.tick(now, &ctx)); }
        let settling = self.surface.surfaces.iter().any(Surface::settling);
        // Lights: only the keys that changed, to the controller's own output port.
        let outs: Vec<String> = l.audio.lock().unwrap().midi_outs.iter().filter(|p| p.open).map(|p| p.name.clone()).collect();
        for s in &mut self.surface.surfaces {
            let msgs = if self.surface.resting { s.dark() } else { s.lights(&ctx) };
            let port = outs.iter().find(|o| **o == s.port).or_else(|| outs.iter().find(|o| s.def.takes(o))).cloned();
            if let Some(port) = port { for d in msgs { let _ = l.client.send(&applink::msg::ClientMsg::MidiOut { port: port.clone(), d }); } }
        }
        self.surface_feed(&here, &acts);
        drop(ctx);
        let changed = acts.iter().any(|a| matches!(a, Act::Param { .. } | Act::Notes { .. } | Act::Loop { .. }));
        for a in acts { self.surface_act(a, &here, cx); }
        if changed { if let Some(doc) = self.doc.clone() { crate::mixer::flush_auto(&self.mix, &doc, cx); } }
        if settling { window.request_animation_frame(); } // a turn that rests becomes its Undo step
    }

    /// The controllers' files (again when the folder changed) and a surface for each open port one of them takes.
    fn surface_scan(&mut self, now: f64, l: &editor_core::session::Live) {
        let su = &mut self.surface;
        if su.defs.is_empty() || now - su.scanned >= SCAN_MS {
            su.scanned = now;
            let dir = file::folder();
            let stamp = file::stamp(dir.as_deref());
            if su.defs.is_empty() || stamp != su.stamp {
                su.stamp = stamp;
                let (defs, bad) = file::load_all(dir.as_deref());
                if bad != su.problems {
                    if let Some((f, why)) = bad.first() { *self.shared.status.lock().unwrap() = format!("Controller file {f}: {why}"); }
                    su.problems = bad;
                }
                su.defs = defs;
                su.surfaces.clear(); // made again below, from the new files
            }
        }
        let ins: Vec<String> = l.audio.lock().unwrap().midi_ins.iter().filter(|p| p.open).map(|p| p.name.clone()).collect();
        su.surfaces.retain(|s| ins.contains(&s.port));
        for port in &ins {
            if su.surfaces.iter().any(|s| &s.port == port) { continue; }
            if let Some(def) = su.defs.iter().rev().find(|d| d.takes(port)) { su.surfaces.push(Surface::new(def.clone(), port)); }
        }
        let ports: Vec<String> = su.surfaces.iter().map(|s| s.port.clone()).collect();
        if su.ports_sent.as_ref() != Some(&ports) {
            let _ = l.client.send(&applink::msg::ClientMsg::MidiSurface { ports: ports.clone() });
            l.midi.lock().unwrap().set_surfaces(ports.clone());
            su.ports_sent = Some(ports);
        }
    }

    /// The plug-in on the knobs: the one picked in the Device View on the selected track, else its instrument, else
    /// its first; and the MIDI clip for steps: the selected one, else the selected track's under the playhead.
    fn surface_here(&mut self, cx: &mut Context<Self>) -> Here {
        let mut here = Here { dev: None, params: vec![], map: SlotMap::default(), clip: None, track_name: None };
        let Some(doc) = self.doc.clone() else { return here };
        let (song, sel, pick, clips) = { let d = doc.read(cx); (d.song.clone(), d.selected_track.clone(), d.device_pick.clone(), d.selected_clips.ids().to_vec()) };
        let track = sel.as_deref().and_then(|id| song.tracks.iter().chain(song.returns.iter()).find(|t| t.id == id));
        here.track_name = track.map(|t| t.name.clone());
        if let Some(t) = track {
            let mut fx: Vec<&project::types::FxSlot> = t.fx.iter().collect();
            fx.sort_by(|a, b| a.pos.total_cmp(&b.pos));
            let slot = pick.as_ref().filter(|(tr, _)| *tr == t.id).and_then(|(_, k)| fx.iter().find(|s| &s.key == k).copied())
                .or_else(|| fx.iter().find(|s| s.inst).copied()).or_else(|| fx.first().copied());
            if let Some(s) = slot {
                here.dev = Some((t.id.clone(), s.key.clone(), s.name.clone(), s.plugin.clone(), !s.bypass, s.inst));
                if let Some(l) = self.live() {
                    match l.plug_params.lock().unwrap().list(&t.id, &s.key) {
                        Some(list) => here.params = list.clone(),
                        None => if self.surface.asked.insert((t.id.clone(), s.key.clone())) { let _ = l.client.send(&applink::msg::ClientMsg::Params { track: t.id.clone(), key: s.key.clone() }); },
                    }
                }
                let target = |id: &str| format!("fx:{}:{id}", s.key);
                let automated = |id: &str| song.auto_lanes.iter().any(|a| a.node == t.id && a.target == target(id) && !a.pts.is_empty());
                let maps = self.surface.maps.get_or_insert_with(Maps::load);
                here.map = maps.for_plugin(&s.plugin, &here.params, &automated);
            }
        }
        let pos = self.position();
        let midi = |c: &&std::sync::Arc<project::types::Clip>| c.midi && c.notes.is_some();
        let clip = clips.iter().find_map(|id| song.clips.iter().find(|c| &c.id == id).filter(midi))
            .or_else(|| sel.as_deref().and_then(|t| song.clips.iter().filter(midi).find(|c| c.span.t == t && c.span.s <= pos && pos < c.end_tick)));
        if let Some(c) = clip {
            let start0 = project::edit::src_to_ticks(&song, c, c.span.o, 0.0);
            let (start, len) = c.ml.unwrap_or((start0, project::edit::src_to_ticks(&song, c, c.span.n, c.span.o)));
            let playhead = (self.want_playing && pos >= c.span.s && pos < c.end_tick).then(|| {
                let t = start0 + (pos - c.span.s);
                if len > 0.0 && t >= start { start + (t - start) % len } else { t }
            });
            here.clip = Some((c.id.clone(), c.name.clone(), c.notes.clone().unwrap_or_default(), start, len, playhead));
        }
        here
    }

    fn surface_act(&mut self, a: Act, here: &Here, cx: &mut Context<Self>) {
        let Some(doc) = self.doc.clone() else { return };
        match a {
            Act::Param { track, slot, id, v, .. } if id == DEVICE_ON => {
                let name = here.dev.as_ref().map(|d| d.2.clone()).unwrap_or_default();
                let what = format!("Turn {} {name}", if v >= 0.5 { "On" } else { "Off" });
                doc.update(cx, |d, cx| d.write(&what, cx, |e| e.set_fx_bypass(&track, &slot, v < 0.5)));
            }
            Act::Param { track, slot, id, v, commit } => self.midi_effect(&format!("param:{track}:{slot}:{id}"), v, commit, cx),
            Act::Notes { clip, put, remove, what } => {
                let ok = doc.update(cx, |d, cx| d.write(&what, cx, |e| e.edit_notes(&clip, &put, &remove, true, false)).is_some());
                if !ok { self.status("This clip can't change (its track is protected)"); }
            }
            Act::Loop { clip, start, len } => doc.update(cx, |d, cx| d.write("Set Loop End", cx, |e| e.set_midi_loop(&clip, Some((start, len)), true))),
            Act::Pick(dir) => {
                let Some((track, slot, ..)) = here.dev.clone() else { return };
                let song = doc.read(cx).song.clone();
                let Some(t) = song.tracks.iter().chain(song.returns.iter()).find(|t| t.id == track) else { return };
                let mut fx: Vec<&project::types::FxSlot> = t.fx.iter().collect();
                fx.sort_by(|a, b| a.pos.total_cmp(&b.pos));
                let Some(i) = fx.iter().position(|s| s.key == slot) else { return };
                let j = (i as i64 + dir as i64).clamp(0, fx.len() as i64 - 1) as usize;
                let (key, name) = (fx[j].key.clone(), fx[j].name.clone());
                doc.update(cx, |d, cx| { d.device_pick = Some((track.clone(), key)); cx.notify(); });
                self.status(format!("{name} on the knobs"));
            }
            Act::Status(s) => self.status(s),
            Act::Touch { .. } | Act::Layout(_) => {}
        }
    }

    /// What the o11 app hears: the device and its moves, touches and steps; and what it says back.
    fn surface_feed(&mut self, here: &Here, acts: &[Act]) {
        let su = &mut self.surface;
        let Some(link) = su.link.as_mut() else { return };
        for e in link.take() {
            match e {
                Event::Linked => { su.sent_device = None; su.sent_steps = None; }
                Event::Gone => su.resting = false,
                Event::Message(FromApp::Running(r)) => {
                    su.resting = r == Some(false);
                    if !su.resting { su.surfaces.iter_mut().for_each(Surface::relight); }
                }
                Event::Message(FromApp::Hello { .. }) => su.sent_device = None,
                Event::Message(FromApp::Map { id, knobs, keys, .. }) => {
                    if id != su.dev_id { continue; }
                    let (Some((_, _, plugin)), Some(maps)) = (su.shown.as_ref(), su.maps.as_mut()) else { continue };
                    maps.put(plugin, Some(link::map_ids(&here.params, &knobs, &keys)));
                    maps.save();
                    su.sent_device = None;
                }
            }
        }
        if !link.linked { return; }
        let sig = format!("{:?}|{}|{:?}", here.dev, here.params.len(), here.map);
        if su.sent_device.as_deref() != Some(sig.as_str()) {
            su.dev_id += 1;
            let v = match &here.dev {
                Some((track, slot, name, plugin, on, inst)) => {
                    su.shown = Some((track.clone(), slot.clone(), plugin.clone()));
                    link::device(su.dev_id, here.track_name.as_deref().unwrap_or(""), name, *inst, *on, &here.params, &here.map)
                }
                None => { su.shown = None; link::no_device(su.dev_id, here.track_name.as_deref()) }
            };
            link.send(&v);
            su.sent_device = Some(sig);
            su.sent_values.clear();
        }
        // Mapped settings that moved (from Togeda, the plug-in's own window, automation).
        let mapped: BTreeSet<&str> = here.map.knobs.iter().chain(here.map.keys.iter()).flatten().map(String::as_str).collect();
        let vals: Vec<(usize, f64)> = here.params.iter().enumerate().filter(|(_, p)| mapped.contains(p.id.as_str())).map(|(i, p)| (i + 1, p.v)).collect();
        let moved: Vec<serde_json::Value> = vals.iter().filter(|x| !su.sent_values.contains(x)).map(|(i, v)| {
            let p = &here.params[i - 1];
            let max = if p.steps > 0 { p.steps as f64 } else { 1.0 };
            serde_json::json!([i, v * max, p.text])
        }).collect();
        if !moved.is_empty() { link.send(&serde_json::json!({ "t": "values", "id": su.dev_id, "v": moved })); }
        su.sent_values = vals;
        for a in acts { if let Act::Touch { knob, on } = a { link.send(&serde_json::json!({ "t": "touch", "id": su.dev_id, "knob": knob, "on": on })); } }
        let steps = su.surfaces.iter().find(|s| s.layout == Layout::Steps);
        let line = match (steps, &here.clip) {
            (Some(s), Some((id, name, notes, start, len, ph))) => Some(link::steps(s, here.track_name.as_deref(), name, &ClipCtx { id, notes, start: *start, len: *len, playhead: *ph }, self.want_playing, 0.0)),
            (Some(_), None) => Some(serde_json::json!({ "t": "steps", "on": true, "place": "none" })),
            (None, _) => su.sent_steps.as_ref().map(|_| serde_json::json!({ "t": "steps", "on": false })),
        };
        let text = line.as_ref().map(|v| v.to_string());
        if text != su.sent_steps && let Some(v) = line {
            link.send(&v);
            su.sent_steps = if v["on"] == serde_json::Value::Bool(false) { None } else { text };
        }
    }
}

fn here_ctx(h: &Here) -> Ctx<'_> {
    Ctx {
        device: h.dev.as_ref().map(|(track, slot, name, _, on, _)| DeviceCtx { track, slot, name, on: *on, params: &h.params, map: &h.map }),
        clip: h.clip.as_ref().map(|(id, _, notes, start, len, ph)| ClipCtx { id, notes, start: *start, len: *len, playhead: *ph }),
    }
}
