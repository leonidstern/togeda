//! The app's own snapshot path against the old app's bytes. `crates/snapshot/parity/gen.ts` built each project with
//! the TypeScript Model and wrote its doc (`<name>.loro`) and the ESN1 bytes `Engine.fill` made for it (`<name>.bin`,
//! files and solo in `<name>.json`). Here the Rust reader reads the doc and `session::snapshot_input` + `build` make
//! the bytes: the records must be the TypeScript's. (snapshot's own parity.rs builds from the TS-extracted input; this
//! one runs what the app really runs: the reader, the adapter, `mix_of`, the lanes.)
//! Fixtures are frozen: gen.ts needs web/src, which goes away. Regenerate only while it exists.
use editor_core::session;
use std::collections::HashMap;
use std::path::PathBuf;

fn out() -> PathBuf { PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../snapshot/parity/out") }

/// The records of an ESN1 buffer: (op, body).
fn records(b: &[u8]) -> Vec<(u8, Vec<u8>)> {
    let mut at = 8;
    let mut v = vec![];
    while at + 5 <= b.len() {
        let n = u32::from_le_bytes(b[at + 1..at + 5].try_into().unwrap()) as usize;
        v.push((b[at], b[at + 5..(at + 5 + n).min(b.len())].to_vec()));
        at += 5 + n;
    }
    v
}

/// Rewrites a record's track indices through `map` (app index -> the TypeScript's).
fn remap(op: u8, body: &mut [u8], map: &[usize]) {
    let put = |body: &mut [u8], at: usize, signed: bool| {
        let v = i32::from_le_bytes(body[at..at + 4].try_into().unwrap());
        if v >= 0 || !signed { body[at..at + 4].copy_from_slice(&(map[v as usize] as i32).to_le_bytes()); }
    };
    match op {
        2..=5 => put(body, 0, false),            // Track, Vca, Return, Send: the track
        6 => { put(body, 0, false); put(body, 4, true) } // Out: the track and where it goes
        7 | 11 | 12 | 13 => put(body, 0, true),         // Auto, Clip, Note, Ctrl: the track (-1 is Main)
        _ => {}
    }
}

fn run(name: &str) {
    let doc = loro::LoroDoc::new();
    doc.import(&std::fs::read(out().join(format!("{name}.loro"))).unwrap()).unwrap();
    let song = project::read::read_song(project::read::Inputs {
        doc: &doc, project_id: None, name_hint: "parity".into(), comments: None, versions: vec![], plugins: Default::default(),
    });
    let json: serde_json::Value = serde_json::from_slice(&std::fs::read(out().join(format!("{name}.json"))).unwrap()).unwrap();
    let frames: HashMap<String, f64> = json["files"].as_object().unwrap().iter().map(|(k, v)| (k.clone(), v.as_f64().unwrap())).collect();
    let solo: Vec<String> = json["solo"].as_array().unwrap().iter().map(|v| v.as_str().unwrap().to_string()).collect();
    let tl = song.timeline();
    let built = snapshot::build(&session::snapshot_input(&song, &tl, 48000, &frames, |i| i.solo = solo.clone()));
    let want = std::fs::read(out().join(format!("{name}.bin"))).unwrap();
    if built.bytes == want { return; }

    // The old model lists a group or VCA among the tracks in tree order; the app appends them after the clip tracks
    // (session::snapshot_track_ids). Same song, other indices: put the app's records on the TypeScript's numbering
    // and compare them as a set (their order follows the index).
    let ts_ids: Vec<&str> = ["tracks", "returns"].iter().flat_map(|k| json[*k].as_array().unwrap()).map(|t| t["id"].as_str().unwrap()).collect();
    let map: Vec<usize> = session::snapshot_track_ids(&song, &tl).iter().map(|id| ts_ids.iter().position(|t| t == id).expect(id)).collect();
    let (mut a, mut b) = (records(&built.bytes), records(&want));
    let moved = map.iter().enumerate().any(|(i, m)| i != *m);
    if moved { for r in &mut a { remap(r.0, &mut r.1, &map); } a.sort(); b.sort(); }
    if a == b { assert!(moved, "{name}: records are equal but bytes are not"); return; }
    let mut msg = format!("{name}: app {} vs ts {} bytes, {} vs {} records{}\n", built.bytes.len(), want.len(), a.len(), b.len(), if moved { " (indices remapped, sorted)" } else { "" });
    for i in 0..a.len().max(b.len()) {
        if a.get(i) != b.get(i) {
            msg += &format!("first difference at record {i}: app {:?} ts {:?}\n", a.get(i), b.get(i));
            break;
        }
    }
    panic!("{msg}");
}

macro_rules! same {
    ($($n:ident = $f:literal),*) => { $( #[test] fn $n() { run($f) } )* };
}
// takes-comp and warp are left to snapshot's parity.rs (the warp renders) and the comp test there.
same!(audio_fades_gain = "audio-fades-gain", sends_returns = "sends-returns", tempo_map = "tempo-map",
    automation = "automation", groups_vca_solo = "groups-vca-solo", main_minus_6 = "main-minus-6", takes_comp = "takes-comp");

// TODO (MIDI, left while ENG-1/ENG-8 change notes): midi-notes (`midi_notes = "midi-notes"`) should be added here
// once they land, and the scenario extended in gen.ts (while web/src exists) with an `ml` loop, `off`, `op.rp` and a
// velocity other than 100; today it is expected to differ on velocity/chance.
