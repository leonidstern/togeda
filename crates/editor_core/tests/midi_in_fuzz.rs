//! MIDI from controllers never breaks anything (Leo 2026-12-06, "yes" to fuzzing MIDI input): what controllers send
//! reaches the editor as messages (bytes the app's parser split, native/io/Midi.cpp; its own fuzz is
//! native/tests/midi-parser-fuzz-test.cpp). Here proptest sends runs of any messages, the well-formed and the broken
//! (cut short, data bytes over 127, unknown status, empty), from several ports at any times, through everything that
//! reads them: what's kept for Capture MIDI and takes (MidiIn with MIDI Map mode, mapped controls and controller-file
//! ports switching), MIDI Map's mappings of every knob mode and takeover, and the take written into a MIDI clip of
//! a real project. Nothing may panic, and what lands in the project is valid MIDI: pitches and velocities 0-127,
//! notes at least a tick long, lanes 0..1, all finite; a mapping only ever sets values 0..1.
//!
//! `PROPTEST_CASES` (default 64 here) sets how many runs; the nightly's torture step gives it more.
use editor_core::midi::{place_stopped, put_take, to_take, MidiIn, Played};
use editor_core::midimap::{self, Host, Kind, Mapping, MidiMap, Src, TKind, KNOB_MODES, TAKEOVERS};
use project::edit::{Editor, Env};
use proptest::prelude::*;
use std::path::Path;

const PORTS: [&str; 3] = ["Keys", "Pads", "Faders"];

/// A message as a controller (or a broken one) might send it.
fn bytes() -> impl Strategy<Value = Vec<u8>> {
    let status = prop_oneof![
        (0u8..16).prop_map(|c| 0x90 | c), (0u8..16).prop_map(|c| 0x80 | c), (0u8..16).prop_map(|c| 0xB0 | c),
        (0u8..16).prop_map(|c| 0xE0 | c), (0u8..16).prop_map(|c| 0xC0 | c), (0u8..16).prop_map(|c| 0xD0 | c),
        0xF0u8..=0xFF, 0u8..0x80,
    ];
    let data = prop_oneof![8 => 0u8..0x80, 1 => 0x80u8..=0xFF, 1 => Just(0u8), 1 => Just(127u8)];
    let note = (any::<bool>(), 0u8..2, 58u8..64, 0u8..128).prop_map(|(on, ch, p, v)| vec![if on { 0x90 } else { 0x80 } | ch, p, v]);
    let cc = (0u8..2, prop_oneof![0u8..8, 119u8..122], 0u8..128).prop_map(|(ch, n, v)| vec![0xB0 | ch, n, v]);
    prop_oneof![
        6 => note,
        2 => cc,
        8 => (status, prop::collection::vec(data, 0..3)).prop_map(|(s, mut d)| { d.insert(0, s); d }),
        1 => Just(vec![]),
        1 => prop::collection::vec(any::<u8>(), 0..12),
    ]
}

#[derive(Clone, Debug)]
enum Event {
    /// A message from a port after `gap` ms, with the song playing at `pos` (frames) or stopped.
    Msg { port: u8, gap: f64, pos: Option<f64>, d: Vec<u8> },
    MapMode(bool),
    /// MIDI Map starts learning a target.
    Learn(u8),
    /// The mapped controls MidiIn is told about change: (port, cc number).
    Mapped(Vec<(u8, u8)>),
    Surfaces(Vec<u8>),
    BeginTake,
    EndTake,
    Tick(f64),
}

fn event() -> impl Strategy<Value = Event> {
    let gap = prop_oneof![Just(0.0), 0.0f64..50.0, 1000.0f64..20_000.0, Just(f64::from(u32::MAX))];
    let pos = prop_oneof![2 => (0.0f64..500_000.0).prop_map(Some), 1 => Just(None), 1 => (0.0f64..5_000_000.0).prop_map(Some), 1 => Just(Some(-1.0))];
    prop_oneof![
        20 => (0u8..3, gap, pos, bytes()).prop_map(|(port, gap, pos, d)| Event::Msg { port, gap, pos, d }),
        1 => any::<bool>().prop_map(Event::MapMode),
        1 => (0u8..8).prop_map(Event::Learn),
        1 => prop::collection::vec((0u8..3, 0u8..128), 0..4).prop_map(Event::Mapped),
        1 => prop::collection::vec(0u8..3, 0..2).prop_map(Event::Surfaces),
        1 => Just(Event::BeginTake),
        1 => Just(Event::EndTake),
        1 => (0.0f64..2000.0).prop_map(Event::Tick),
    ]
}

const TARGETS: [(&str, TKind); 8] = [("vol:t1", TKind::Cont), ("pan:t1", TKind::Cont), ("mute:t1", TKind::Toggle), ("play", TKind::Trigger),
    ("stop", TKind::Trigger), ("loop", TKind::Toggle), ("vol:master", TKind::Cont), ("fx:t1:a:gain", TKind::Cont)];

/// A window that only remembers what was set, and fails on a value outside 0..1.
#[derive(Default)]
struct Window { values: std::collections::HashMap<String, f64>, bad: Option<String> }
impl Host for Window {
    fn kind(&self, key: &str) -> Option<TKind> { TARGETS.iter().find(|t| t.0 == key).map(|t| t.1) }
    fn get(&self, key: &str) -> f64 { self.values.get(key).copied().unwrap_or(0.5) }
    fn set(&mut self, key: &str, v: f64, _commit: bool) {
        if !(0.0..=1.0).contains(&v) && self.bad.is_none() { self.bad = Some(format!("{key} set to {v}")); }
        self.values.insert(key.to_string(), v);
    }
    fn can_edit(&self) -> bool { true }
}

/// Mappings of every knob mode and takeover, 14-bit faders too, on the ports above.
fn mappings() -> Vec<Mapping> {
    let mut out = vec![];
    for (i, (target, _)) in TARGETS.iter().enumerate() {
        let kind = [Kind::Cc, Kind::Note, Kind::Pb][i % 3];
        out.push(Mapping {
            id: format!("m{i}"), src: Src { port: PORTS[i % 3].into(), kind, ch: (i % 2) as u8, n: if kind == Kind::Cc { 7 + i as u8 } else { 60 + i as u8 }, hi: i == 0 },
            target: target.to_string(), min: [0.0, 0.2, 1.0][i % 3], max: [1.0, 0.8, 0.0][i % 3], takeover: TAKEOVERS[i % 3], knob: KNOB_MODES[i % 5],
        });
    }
    out
}

fn run(events: &[Event]) -> Result<(), String> {
    let mut midi = MidiIn::default();
    let mut map = MidiMap::new(mappings());
    let mut win = Window::default();
    let mut now = 0.0f64;
    let mut takes = vec![];
    for e in events {
        match e {
            Event::Msg { port, gap, pos, d } => {
                now += gap;
                let port = PORTS[*port as usize];
                let _ = midimap::decode(d);
                if map.message(port, d, now, &mut win) == midimap::Handled::Played {
                    midi.add_from(port, Played { at: now, pos: *pos, d: d.clone() });
                }
            }
            Event::MapMode(on) => { map.set_on(*on); midi.set_mapped(map.sources(), *on); }
            Event::Learn(i) => { let k = TARGETS[*i as usize % TARGETS.len()].0; map.learn(Some(k), &win); }
            Event::Mapped(v) => {
                let srcs = v.iter().map(|(p, n)| Src { port: PORTS[*p as usize].into(), kind: Kind::Cc, ch: 0, n: *n, hi: n % 2 == 0 }).collect();
                midi.set_mapped(srcs, map.on);
            }
            Event::Surfaces(v) => midi.set_surfaces(v.iter().map(|p| PORTS[*p as usize].to_string()).collect()),
            Event::BeginTake => midi.begin_take(),
            Event::EndTake => takes.push(midi.end_take()),
            Event::Tick(ms) => { now += ms; map.tick(now, &mut win); }
        }
        if let Some(b) = &win.bad { return Err(format!("a mapping {b}")); }
    }
    map.flush(&mut win);
    if let Some(b) = &win.bad { return Err(format!("a mapping {b}")); }
    let _ = midi.take_pending();
    let _ = midi.lit();
    takes.push(midi.end_take());

    // Each take and the last phrase (Capture MIDI) as notes, then into a real project's MIDI track.
    let ppq = project::PPQ;
    let mut ed = Editor::open(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../fixtures/parity/midi.togeda"), "u1",
        Env::fixed_from(1_700_000_000_000.0, 1)).map_err(|e| e.to_string())?;
    let track = ed.song().tracks.iter().find(|t| t.midi).map(|t| t.id.clone()).ok_or("the fixture has no MIDI track")?;
    let phrase = place_stopped(&midi.phrase(), 4.0 * ppq, ppq / 500.0);
    let mut sets: Vec<Vec<(f64, Vec<u8>)>> = takes.iter().map(|t| t.iter().filter_map(|p| p.pos.map(|f| (f / 48_000.0 * 2.0 * ppq, p.d.clone()))).collect()).collect();
    sets.push(phrase);
    for (i, evs) in sets.iter().enumerate() {
        let end = evs.iter().map(|e| e.0).fold(0.0, f64::max) + ppq;
        let take = to_take(evs, end);
        for n in &take.notes {
            if !(0..=127).contains(&n.p) || !(0..=127).contains(&n.v) || !n.t.is_finite() || !(n.d >= 1.0 && n.d.is_finite()) {
                return Err(format!("take {i}: a note {n:?} isn't valid MIDI"));
            }
        }
        for (lane, pts) in &take.cc {
            if let Some(p) = pts.iter().find(|p| !p.0.is_finite() || !(0.0..=1.0).contains(&p.1)) { return Err(format!("take {i}: lane {lane} has {p:?}")); }
        }
        ed.tx("Record", |e| { put_take(e, &track, &take, "Take"); });
    }
    let song = ed.song();
    for c in song.clips.iter().filter(|c| c.span.t == track) {
        for n in c.notes.iter().flat_map(|n| n.iter()) {
            if !(0..=127).contains(&n.p) || !(0..=127).contains(&n.v) || !(n.d > 0.0 && n.d.is_finite()) || !n.t.is_finite() {
                return Err(format!("clip {} holds a note that isn't valid MIDI: pitch {} velocity {} at {} for {}", c.id, n.p, n.v, n.t, n.d));
            }
        }
    }
    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: std::env::var("PROPTEST_CASES").ok().and_then(|v| v.parse().ok()).unwrap_or(64),
        ..ProptestConfig::default()
    })]

    #[test]
    fn any_controller_messages_leave_valid_midi(events in prop::collection::vec(event(), 0..300)) {
        if let Err(e) = run(&events) { prop_assert!(false, "{e}"); }
    }
}

/// Found by the run above: a control change with a data byte over 127 made a lane point at 1.28, and one heard before
/// the song's start a point at a negative tick.
#[test]
fn a_take_leaves_out_data_bytes_over_127_and_starts_at_the_song_start() {
    let take = to_take(&[(-40.0, vec![0xBE, 2, 162]), (-40.0, vec![0xB0, 2, 64]), (-10.0, vec![0x90, 60, 200])], 960.0);
    assert_eq!(take.cc.get("2").map(Vec::as_slice), Some(&[(0.0, 64.0 / 127.0)][..]));
    assert!(take.notes.is_empty(), "a note on with velocity 200 is no MIDI: {:?}", take.notes);
}
