//! What controllers send, as the editor gets it from the app: each input is cut into messages (a length byte, a
//! port byte, a gap byte, then the bytes), kept as the editor keeps them, and turned into a take.
#![no_main]
use editor_core::midi::{to_take, MidiIn, Played};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let mut midi = MidiIn::default();
    let mut evs = vec![];
    let (mut i, mut now) = (0usize, 0.0f64);
    midi.begin_take();
    while i + 3 <= data.len() {
        let (len, port, gap) = (data[i] as usize % 6, data[i + 1] % 3, data[i + 2] as f64 * 40.0);
        i += 3;
        let d = data[i..(i + len).min(data.len())].to_vec();
        i += len;
        now += gap;
        let pos = (port != 2).then_some(now * 48.0);
        evs.push((now, d.clone()));
        midi.add_from(["Keys", "Pads", "Faders"][port as usize], Played { at: now, pos, d });
    }
    let _ = midi.phrase();
    let _ = midi.end_take();
    let take = to_take(&evs, now + 960.0);
    for n in &take.notes { assert!((0..=127).contains(&n.p) && (0..=127).contains(&n.v) && n.d >= 1.0, "a note that isn't MIDI: {n:?}"); }
    for pts in take.cc.values() { for p in pts { assert!((0.0..=1.0).contains(&p.1) && p.0 >= 0.0, "a lane point {p:?}"); } }
});
