//! Byte parity with the TypeScript: parity/out/<name>.bin is what Engine.fill wrote for a project built with the
//! page's Model, parity/out/<name>.json the same project as a SnapshotInput. Regenerate with
//! `node crates/snapshot/parity/run.mjs` (needs web/node_modules).
use std::path::PathBuf;
use togeda_snapshot::{build, SnapshotInput};

fn out() -> PathBuf { PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("parity/out") }

/// The records of an ESN1 buffer, for a readable diff: (offset, op, body).
fn records(b: &[u8]) -> Vec<(usize, u8, Vec<u8>)> {
    let mut at = 8;
    let mut v = vec![];
    while at + 5 <= b.len() {
        let n = u32::from_le_bytes(b[at + 1..at + 5].try_into().unwrap()) as usize;
        v.push((at, b[at], b[at + 5..(at + 5 + n).min(b.len())].to_vec()));
        at += 5 + n;
    }
    v
}

fn compare(name: &str) -> (Vec<String>, bool) {
    let want = std::fs::read(out().join(format!("{name}.bin"))).unwrap();
    let inp: SnapshotInput = serde_json::from_slice(&std::fs::read(out().join(format!("{name}.json"))).unwrap()).unwrap();
    let got = build(&inp);
    if got.bytes == want { return (got.gaps, true); }
    let (a, b) = (records(&got.bytes), records(&want));
    let mut msg = format!("{name}: {} vs {} bytes, {} vs {} records\n", got.bytes.len(), want.len(), a.len(), b.len());
    for i in 0..a.len().max(b.len()) {
        if a.get(i).map(|r| (&r.1, &r.2)) != b.get(i).map(|r| (&r.1, &r.2)) {
            msg += &format!("first difference at record {i}: rust {:?} ts {:?}\n", a.get(i), b.get(i));
            break;
        }
    }
    panic!("{msg}");
}

macro_rules! same {
    ($($n:ident = $f:literal),*) => { $(
        #[test] fn $n() { let (gaps, ok) = compare($f); assert!(ok); assert!(gaps.is_empty(), "{gaps:?}"); }
    )* };
}
same!(audio_fades_gain = "audio-fades-gain", sends_returns = "sends-returns", midi_notes = "midi-notes",
    tempo_map = "tempo-map", automation = "automation", groups_vca_solo = "groups-vca-solo", takes_comp = "takes-comp");

/// Known gap: a warped clip's render. The Rust says so (Built::gaps) and the bytes differ from the TypeScript's.
#[test]
fn warp_is_a_listed_gap() {
    let inp: SnapshotInput = serde_json::from_slice(&std::fs::read(out().join("warp-gap.json")).unwrap()).unwrap();
    let got = build(&inp);
    assert_eq!(got.gaps.len(), 1, "{:?}", got.gaps);
    let want = std::fs::read(out().join("warp-gap.bin")).unwrap();
    assert_ne!(got.bytes, want, "the gap closed: make warp a normal scenario");
}

/// The Rust reader's comp (`Editor::comp_pieces`) is the TypeScript's `Model.compPieces` for the same song: the
/// takes-comp scenario writes its doc too (`takes-comp.loro`), and its JSON lists what the TS comp plays.
#[test]
fn comp_pieces_match_the_model() {
    let doc = loro::LoroDoc::new();
    doc.import(&std::fs::read(out().join("takes-comp.loro")).unwrap()).unwrap();
    let song = togeda_project::read::read_song(togeda_project::read::Inputs {
        doc: &doc, project_id: None, name_hint: "parity".into(), comments: None, versions: vec![], plugins: Default::default(),
    });
    let inp: SnapshotInput = serde_json::from_slice(&std::fs::read(out().join("takes-comp.json")).unwrap()).unwrap();
    let ours: Vec<_> = song.tracks.iter().filter(|t| !t.lanes.is_empty()).flat_map(|t| {
        togeda_project::edit::Editor::comp_pieces(&song, t, None).into_iter().map(|(c, s, e)| togeda_snapshot::input::CompIn { track: t.id.clone(), clip: c.id.clone(), s, e })
    }).collect();
    assert!(inp.comps.len() > 5, "the scenario has a comp: {:?}", inp.comps);
    assert_eq!(ours, inp.comps);
}
